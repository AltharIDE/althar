import { mkdirSync, mkdtempSync } from 'node:fs'
import { removeTreeSync } from '@althar/testing'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { AcpConnection } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { afterEach, vi } from 'vitest'
import { Effect, Layer, Stream } from 'effect'
import { SqlClient } from 'effect/sql'
import { until } from '@althar/testing/effect'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { compatibilityAgentMain } from '@althar/provider-adapters/testing'
import { connect, externalDefinition, qualifyAcp } from '@althar/provider-adapters'

import { AgentCatalog } from '../../../src/agents/installs/agentCatalog'
import { Agents } from '../../../src/store/instance/config'
import { decideReader } from '../../../src/policy/rules/readerRules'
import { Models } from '../../../src/agents/models/models'
import { setAgentOff } from '../../../src/agents/models/preferences'
import { Sessions } from '../../../src/sessions/sessions'
import { Projects } from '../../../src/workspace/projects/projects'
import { reviewCopyOf } from '../../../src/workspace/worktrees/reviewCopy'
import { Plans } from '../../../src/workflow/plans/plans'
import { Instance } from '../../../src/store/instance/instance'
import { Coordinator } from '../../../src/coordinator/coordinator'
import * as Runtime from '../../../src/runtime'
import { runtime as baseRuntime, fakeAgents, repository } from '../../support/support'
const mutableAgents = Layer.effect(
  Agents,
  Effect.map(Agents, (all) => Agents.from(all.list)),
).pipe(Layer.provide(fakeAgents()))
const runtime = (file = ':memory:') => baseRuntime(file, {}, { agents: mutableAgents })
const folders: string[] = []
const folder = () => {
  const path = mkdtempSync(join(tmpdir(), 'althar-test-acp-'))
  folders.push(path)
  return path
}

const connection = (): AcpConnection => ({
  id: 'acp-example',
  name: 'Example',
  command: join(folder(), 'missing-agent'),
  args: ['acp'],
  mode: 'ask',
  readerMode: 'read',
  modeOption: 'mode',
  modelOption: 'model',
  effortOption: null,
  held: {},
  registryId: null,
  registryVersion: null,
})
const database = () => join(folder(), 'profile.sqlite')
afterEach(() => {
  vi.unstubAllGlobals()
  for (const path of folders.splice(0)) removeTreeSync(path)
})

/** What Settings says of one that is ready: no check would change it, so it offers none. */
const CANNOT_REVIEW =
  'It can lead tasks and coordinate. Agents added in Settings can’t review yet: choose another for reviews, such as Claude Code or Codex.'

describe('the person’s saved ACP connections', () => {
  it.live('keeps native Copilot sessions working beside dynamically registered ACP connections', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const spec = connection()
        const all = Agents.fromRegistry(undefined, undefined, (accountId) => {
          assert.strictEqual(accountId, 'native-account')
          return {
            models: async () => [{ id: 'native-model', name: 'Native model', context: 128_000, output: 4096, images: false }],
            complete: async () => ({ text: 'Native Copilot ready', tools: [] }),
          }
        })
        const [external] = Agents.fromRegistry(undefined, undefined, undefined, [externalDefinition({ ...spec, id: 'acp-example' })]).list
        if (external === undefined) throw new Error('Missing external ACP connection')
        all.register?.(external)
        assert.strictEqual((yield* all.get(spec.id)).transport(folder())._tag, 'Process')
        const native = yield* all.get('copilot-direct')
        const cwd = folder()
        const transport = native.transport(cwd, { ALTHAR_COPILOT_ACCOUNT: 'native-account' })
        assert.strictEqual(transport._tag, 'InProcess')
        const client = yield* connect({
          transport,
          onPermission: () => Effect.die(new Error('This test should not call tools.')),
        })
        const session = yield* client.newSession({ cwd, mode: 'ask' })
        const events = yield* Stream.runCollect(session.prompt('Say ready.'))
        assert.isTrue(events.some((event) => event._tag === 'AgentMessage' && event.text.includes('Native Copilot ready')))
        all.remove?.(spec.id)
        assert.strictEqual((yield* all.get('copilot-direct')).definition.native, 'copilot')
        assert.strictEqual((yield* Effect.flip(all.get(spec.id)))._tag, 'UnknownAgent')
      }),
    ),
  )

  it.live('refuses saves when the runtime has a fixed agent list', () =>
    Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      const failed = yield* Effect.flip(catalog.save(connection()))
      assert.include(failed.message, 'does not support adding agents')
      assert.isEmpty((yield* catalog.read()).connections)
    }).pipe(Effect.provide(baseRuntime())),
  )
  it.live('qualifies a real child process, records its exit, registers its version, then revokes qualification on edit', () =>
    Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      const agents = yield* Agents
      const sql = yield* SqlClient.SqlClient
      const spec = { ...connection(), command: 'bun', args: [compatibilityAgentMain] }
      yield* catalog.save(spec)
      yield* catalog.check(spec.id)
      const result = yield* until(catalog.read(), (state) => state.connections[0]?.state !== 'checking')
      // Compared whole, so a check that failed says why.
      const checked = result.connections[0]
      assert.deepStrictEqual(
        { state: checked?.state, version: checked?.version, reader: checked?.reader },
        // Its bridge is none Althar knows to say whose tool a call is, so nothing it asks for is Althar's.
        { state: 'ready', version: '1.2.3', reader: false },
      )
      assert.strictEqual((yield* agents.get(spec.id)).definition.noReader, true)
      const transport = (yield* agents.get(spec.id)).transport(tmpdir())
      if (transport._tag === 'Process') assert.strictEqual(transport.expectedVersion, '1.2.3')
      const [process] = yield* sql<{
        pid: number | null
        state: string
        endedAt: string | null
      }>`SELECT pid, state, ended_at FROM processes WHERE purpose = 'probe'`
      assert.isNotNull(process?.pid)
      assert.strictEqual(process?.state, 'exited')
      assert.isNotNull(process?.endedAt)
      yield* catalog.save({ ...spec, name: 'Edited' })
      assert.strictEqual((yield* catalog.read()).connections[0]?.state, 'unchecked')
      assert.strictEqual((yield* Effect.flip(agents.get(spec.id)))._tag, 'UnknownAgent')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('checks a reviewer by the rules it works by: only a call its bridge names as Althar’s passes', () =>
    Effect.gen(function* () {
      const definition = externalDefinition({ ...connection(), id: 'acp-example' })
      const named = { ...definition, permissions: { ...definition.permissions, names: 'own' as const } }
      const reads = (of: typeof definition, ...args: ReadonlyArray<string>) =>
        qualifyAcp(
          of,
          (cwd) => ({ _tag: 'Process', spec: { command: 'bun', args: [compatibilityAgentMain, ...args] }, cwd }),
          (request) => decideReader(request).verdict === 'allow',
        ).pipe(Effect.map((check) => check.reader))
      // One that asks to read a file by a title such as `Read: notes.md` is let read it, as at work.
      assert.deepStrictEqual(yield* Effect.all([reads(named), reads(named, 'asks-read'), reads(named, 'asks-file'), reads(definition)]), [
        true,
        false,
        true,
        false,
      ])
    }),
  )

  it.live('keeps a connection whose requests for Althar’s tools a reading role is refused to leading tasks, across a restart', () => {
    const file = database()
    const spec = { ...connection(), command: 'bun', args: [compatibilityAgentMain, 'asks-mcp'] }
    const check = Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      yield* catalog.save(spec)
      yield* catalog.check(spec.id)
      const result = yield* until(catalog.read(), (state) => state.connections[0]?.state !== 'checking')
      const checked = result.connections[0]
      assert.deepInclude(checked, { state: 'ready', version: '1.2.3', reader: false })
      assert.include(checked?.reason ?? '', CANNOT_REVIEW)
      assert.strictEqual((yield* (yield* Agents).get(spec.id)).definition.noReader, true)
    }).pipe(Effect.provide(runtime(file)))
    const again = Effect.gen(function* () {
      assert.strictEqual((yield* (yield* Agents).get(spec.id)).definition.noReader, true)
      const projects = yield* Projects
      const sessions = yield* Sessions
      const { projectId: opened } = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const projectId = opened as ProjectId
      // The coordinator starts there: it is in the asking mode, by the project's rules, which the reading half says nothing of.
      const coordinator = yield* (yield* Coordinator).thread(projectId)
      yield* sessions.start({ threadId: coordinator, agentId: spec.id })
      yield* sessions.stop(coordinator)
      // A task's reviewer is held to the reader rules: it never starts there, but on another, or says why it can't.
      const title = 'Retry checkout'
      const { taskId } = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', { title }), projectId, title })
      const threadId = 'thr_11111111111111111111111111111111'
      const plans = yield* Plans
      const actorId = (yield* Instance).personId
      const steps = [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }] as const
      yield* plans.start(yield* plans.propose({ projectId, taskId, steps, reason: null, actorId, held: true }), actorId)
      const sql = yield* SqlClient.SqlClient
      yield* sql`INSERT INTO threads (id, project_id, kind, task_id, execution_id, node_key, created_at)
        SELECT ${threadId}, r.project_id, 'step', r.task_id, e.id, 'review', '2026-01-01T00:00:00.000Z'
        FROM runs r JOIN workflow_executions e ON e.run_id = r.id WHERE r.task_id = ${taskId}`
      // Its copy of the work, there already.
      const [work] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${taskId}`
      mkdirSync(reviewCopyOf(work?.path ?? assert.fail('no worktree')), { recursive: true })
      const others = (yield* Agents).list.map(({ definition }) => definition.id as string).filter((id) => id !== spec.id)
      for (const id of others) yield* setAgentOff(id, true)
      const failed = yield* Effect.flip(sessions.start({ threadId, agentId: spec.id }))
      assert.include(failed instanceof Error ? failed.message : String(failed), `${spec.name} can’t review, and no other agent has room`)
      for (const id of others) yield* setAgentOff(id, false)
      const sessionId = yield* sessions.start({ threadId, agentId: spec.id })
      const [started] = yield* sql<{ agentId: string }>`SELECT agent_id FROM provider_sessions WHERE id = ${sessionId}`
      assert.include(others, started?.agentId)
    }).pipe(Effect.provide(runtime(file)))
    return Effect.andThen(check, again)
  })

  it.live('reports the advertised modes when a real agent rejects the configured reader mode', () =>
    Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      const spec = { ...connection(), command: 'bun', args: [compatibilityAgentMain], readerMode: 'not-offered' }
      yield* catalog.save(spec)
      yield* catalog.check(spec.id)
      const result = yield* until(catalog.read(), (state) => state.connections[0]?.state !== 'checking')
      assert.strictEqual(result.connections[0]?.state, 'failed')
      assert.include(result.connections[0]?.reason ?? '', 'offers: ask, read, bypass')
    }).pipe(Effect.provide(runtime())),
  )
  it.live('keeps connections unchanged while their conversations are active', () =>
    Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      const spec = connection()
      yield* catalog.save(spec)
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const threadId = yield* (yield* Coordinator).thread(project.projectId)
      const sql = yield* SqlClient.SqlClient
      const id = yield* newId(Ids.providerSession)
      yield* sql`INSERT INTO provider_sessions ${sql.insert({ id, projectId: project.projectId, threadId, agentId: spec.id, state: 'active', startedAt: new Date().toISOString() })}`
      for (const action of [catalog.save({ ...spec, name: 'Changed' }), catalog.check(spec.id), catalog.remove(spec.id)]) {
        const failed = yield* Effect.flip(action)
        assert.include(failed.message, 'active conversations')
      }
      assert.strictEqual((yield* catalog.read()).connections[0]?.connection.name, spec.name)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('recovers interrupted checks and isolates corrupt saved metadata without enabling blocked agents', () => {
    const file = database()
    const spec = connection()
    const seed = Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      for (const [key, value] of [
        [`acp:${instance.deviceId}:${spec.id}`, JSON.stringify({ connection: spec, state: 'checking', reason: null, version: null })],
        [
          `acp:${instance.deviceId}:acp-blocked`,
          JSON.stringify({ connection: { ...spec, id: 'acp-blocked', command: 'devin' }, state: 'ready', reason: null, version: '1' }),
        ],
        [`acp:${instance.deviceId}:acp-broken`, 'invalid'],
        [`acp-registry:${instance.deviceId}`, '{}'],
        [`acp-revision:${instance.deviceId}`, 'invalid'],
      ])
        yield* sql`INSERT INTO settings ${sql.insert({ key, value, updatedAt: new Date().toISOString() })} ON CONFLICT(key) DO UPDATE SET value = excluded.value`
    }).pipe(Effect.provide(runtime(file)))
    const read = Effect.gen(function* () {
      const state = yield* (yield* AgentCatalog).read()
      assert.strictEqual(state.revision, 0)
      assert.strictEqual(state.connections.find((one) => one.connection.id === spec.id)?.state, 'unchecked')
      assert.strictEqual(state.connections.find((one) => one.connection.id === 'acp-blocked')?.state, 'failed')
      assert.include(state.problem ?? '', 'catalog could not be read')
      assert.strictEqual((yield* Effect.flip((yield* Agents).get('acp-blocked')))._tag, 'UnknownAgent')
    }).pipe(Effect.provide(runtime(file)))
    return Effect.andThen(seed, read)
  })
  it.live('refuses a known blocked custom command before starting a compatibility process', () =>
    Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      const spec = { ...connection(), command: 'npx', args: ['--yes', 'droid@1.12.1', 'exec', '--output-format', 'acp-daemon'] }
      yield* catalog.save(spec)
      const failed = yield* Effect.flip(catalog.check(spec.id))
      assert.include(failed.message, 'Script')
      const sql = yield* SqlClient.SqlClient
      assert.deepStrictEqual(yield* sql`SELECT id FROM processes WHERE purpose = 'probe'`, [])
    }).pipe(Effect.provide(runtime())),
  )
  it.live('restores a qualified connection with its version gate, and a newly registered agent reaches the model catalog', () => {
    const file = database()
    const spec = connection()
    const save = Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      yield* catalog.save(spec)
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE settings SET value = ${JSON.stringify({ connection: spec, state: 'ready', version: '1.2.3', reason: null })} WHERE key = ${`acp:${instance.deviceId}:${spec.id}`}`
    }).pipe(Effect.provide(runtime(file)))
    const read = Effect.gen(function* () {
      const agents = yield* Agents
      const entry = yield* agents.get(spec.id)
      // Checked before the check looked at a reading role: it leads, and no check would let it review yet.
      assert.strictEqual(entry.definition.noReader, true)
      assert.include((yield* (yield* AgentCatalog).read()).connections[0]?.reason ?? '', CANNOT_REVIEW)
      const transport = entry.transport(tmpdir())
      assert.strictEqual(transport._tag, 'Process')
      if (transport._tag === 'Process') assert.strictEqual(transport.expectedVersion, '1.2.3')
      const models = yield* Models
      agents.remove?.(spec.id)
      assert.isFalse((yield* models.catalog).some((one) => one.agentId === spec.id))
      agents.register?.(entry)
      assert.isTrue((yield* models.catalog).some((one) => one.agentId === spec.id))
    }).pipe(Effect.provide(runtime(file)))
    return Effect.andThen(save, read)
  })
  it.live('keeps a new command unavailable until it passes, and removes it without making it runnable', () =>
    Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      const agents = yield* Agents
      yield* catalog.remove('claude-code')
      assert.strictEqual((yield* agents.get('claude-code')).definition.id, 'claude-code')
      const spec = connection()
      const revision = yield* catalog.save(spec)
      const read = yield* catalog.read()
      assert.strictEqual(read.revision, revision)
      assert.strictEqual(read.connections[0]?.state, 'unchecked')
      assert.strictEqual((yield* Effect.flip(agents.get(spec.id)))._tag, 'UnknownAgent')
      assert.isAbove(yield* catalog.remove(spec.id), revision)
      assert.deepStrictEqual((yield* catalog.read()).connections, [])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('retains the command across a restart, then keeps its removal', () => {
    const file = database()
    const spec = connection()
    const save = Effect.gen(function* () {
      yield* (yield* AgentCatalog).save(spec)
    }).pipe(Effect.provide(runtime(file)))
    const read = Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      assert.deepStrictEqual(
        (yield* catalog.read()).connections.map((one) => one.connection),
        [spec],
      )
      yield* catalog.remove(spec.id)
    }).pipe(Effect.provide(runtime(file)))
    const removed = Effect.gen(function* () {
      assert.deepStrictEqual((yield* (yield* AgentCatalog).read()).connections, [])
    }).pipe(Effect.provide(runtime(file)))
    return Effect.andThen(save, Effect.andThen(read, removed))
  })

  it.live('rejects an unsafe mode and invalid input without replacing a saved connection', () =>
    Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      const spec = connection()
      yield* catalog.save(spec)
      for (const command of ['\0', ` ${spec.command}`])
        assert.include((yield* Effect.flip(catalog.save({ ...spec, command }))).message, 'executable')
      assert.include((yield* Effect.flip(catalog.check('acp-missing'))).message, 'Save the connection')
      const bad = yield* Effect.flip(catalog.save({ ...spec, mode: 'bypassPermissions' }))
      assert.include(bad.message, 'Choose modes')
      yield* Effect.flip(catalog.save({ ...spec, id: '../not-a-connection' }))
      assert.deepStrictEqual((yield* catalog.read()).connections[0]?.connection, spec)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('returns while a check runs and reports a missing executable on that connection', () =>
    Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      const spec = connection()
      yield* catalog.save(spec)
      yield* catalog.check(spec.id)
      const done = yield* until(catalog.read(), (read) => read.connections[0]?.state === 'failed')
      assert.isNotNull(done.connections[0]?.reason)
      assert.strictEqual((yield* Effect.flip((yield* Agents).get(spec.id)))._tag, 'UnknownAgent')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('cancels a check that has not initialized without letting its late result restore the connection', () =>
    Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      const sql = yield* SqlClient.SqlClient
      const spec = { ...connection(), command: 'bun', args: ['-e', 'setInterval(() => {}, 1000)'] }
      yield* catalog.save(spec)
      const revision = yield* catalog.check(spec.id)
      assert.strictEqual(yield* catalog.check(spec.id), revision)
      assert.include((yield* Effect.flip(catalog.save(spec))).message, 'Cancel the compatibility check')
      yield* until(sql<{ state: string }>`SELECT state FROM processes WHERE purpose = 'probe'`, (rows) =>
        rows.some((row) => row.state === 'launching'),
      )
      yield* catalog.remove(spec.id)
      yield* until(
        sql<{ endedAt: string | null }>`SELECT ended_at FROM processes WHERE purpose = 'probe'`,
        (rows) => rows.length > 0 && rows.every((row) => row.endedAt !== null),
      )
      assert.deepStrictEqual((yield* catalog.read()).connections, [])
      assert.strictEqual((yield* Effect.flip((yield* Agents).get(spec.id)))._tag, 'UnknownAgent')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('registry metadata', () => {
  it.live('coalesces concurrent refreshes and explains a network refusal without dropping the profiles', () => {
    let rejectRemote: (reason: unknown) => void = () => undefined
    const remote = new Promise<Response>((_resolve, reject) => {
      rejectRemote = reject
    })
    void remote.catch(() => undefined)
    const fetch = vi.fn(() => remote)
    vi.stubGlobal('fetch', fetch)
    return Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      assert.isTrue((yield* catalog.read(true)).refreshing)
      assert.isTrue((yield* catalog.read(true)).refreshing)
      yield* until(
        Effect.sync(() => fetch.mock.calls.length),
        (count) => count === 1,
      )
      rejectRemote('offline')
      const result = yield* until(catalog.read(), (state) => !state.refreshing)
      assert.strictEqual(fetch.mock.calls.length, 1)
      assert.include(result.problem ?? '', 'offline')
      assert.isTrue(result.items.some((one) => one.id === 'cursor'))
    }).pipe(Effect.provide(runtime()))
  })
  for (const [name, response] of [
    ['an oversized advertised response', () => new Response('{}', { headers: { 'content-length': '2000001' } })],
    ['an oversized streamed response', () => new Response('x'.repeat(2000001))],
    ['an empty response', () => new Response(null)],
    ['invalid metadata', () => new Response('not json')],
  ] as const)
    it.live(`retains the setup profiles after ${name}`, () => {
      vi.stubGlobal(
        'fetch',
        vi.fn(async () => response()),
      )
      return Effect.gen(function* () {
        const catalog = yield* AgentCatalog
        yield* catalog.read(true)
        const result = yield* until(catalog.read(), (state) => !state.refreshing)
        assert.isNotNull(result.problem)
        assert.isTrue(result.items.some((one) => one.id === 'cursor'))
        assert.isEmpty(result.connections)
      }).pipe(Effect.provide(runtime()))
    })

  it.live('preserves mode-less profiles, environment and mode options, platform gaps and known blockers across a restart', () => {
    const file = database()
    const agents = ['pi-acp', 'muse-code', 'letta', 'devin'].map((id) => ({
      id,
      name: id,
      version: '1.2.3',
      repository: 'https://example.test/source',
      distribution: { npx: { package: `${id}@1.2.3`, env: { EXTRA: 'kept' } } },
    }))
    vi.stubGlobal(
      'fetch',
      vi.fn(
        async () =>
          new Response(
            JSON.stringify({
              agents: [
                ...agents,
                {
                  id: 'unsupported',
                  name: 'Unsupported',
                  version: '1',
                  website: 'https://example.test/setup',
                  distribution: { binary: { 'missing-platform': { cmd: 'missing' } } },
                },
              ],
            }),
          ),
      ),
    )
    const verify = (refresh: boolean) =>
      Effect.gen(function* () {
        const catalog = yield* AgentCatalog
        if (refresh) yield* catalog.read(true)
        const result = yield* until(catalog.read(), (state) => !state.refreshing)
        assert.strictEqual(result.items.find((one) => one.id === 'pi-acp')?.mode, null)
        assert.strictEqual(result.items.find((one) => one.id === 'letta')?.modeOption, 'permissions')
        assert.deepInclude(result.items.find((one) => one.id === 'muse-code')?.env, { EXTRA: 'kept', MUSE_EXPERIMENTAL_ACP: 'on' })
        assert.strictEqual(result.items.find((one) => one.id === 'unsupported')?.command, null)
        assert.include(result.items.find((one) => one.id === 'devin')?.problem ?? '', 'edits')
        assert.strictEqual(result.items.find((one) => one.id === 'devin')?.command, null)
      }).pipe(Effect.provide(runtime(file)))
    return Effect.andThen(verify(true), verify(false))
  })
  const index = {
    agents: [
      {
        id: 'example',
        name: 'Example Agent',
        version: '1.2.3',
        description: 'A test agent',
        distribution: { npx: { package: 'example@1.2.3', args: ['--acp'] } },
      },
    ],
  }
  it.live('refreshes behind the read, retains the last good catalog after a failure, and never saves a connection by browsing', () => {
    const fetch = vi.fn(async () => new Response(JSON.stringify(index)))
    vi.stubGlobal('fetch', fetch)
    return Effect.gen(function* () {
      const catalog = yield* AgentCatalog
      const first = yield* catalog.read(true)
      assert.isTrue(first.refreshing)
      const loaded = yield* until(catalog.read(), (read) => !read.refreshing)
      assert.strictEqual(loaded.items.find((one) => one.id === 'example')?.version, '1.2.3')
      assert.deepStrictEqual(loaded.connections, [])
      fetch.mockImplementation(async () => new Response('wrong', { status: 503 }))
      yield* catalog.read(true)
      const failed = yield* until(catalog.read(), (read) => !read.refreshing)
      assert.include(failed.problem ?? '', '503')
      assert.isTrue(failed.items.some((one) => one.id === 'example'))
    }).pipe(Effect.provide(runtime()))
  })
})

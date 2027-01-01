import { randomBytes } from 'node:crypto'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync, StatementSync } from 'node:sqlite'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Context, Duration, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'

import { connection, services } from '../../src/api/api'
import * as Runtime from '../../src/runtime'
import { Agents } from '../../src/store/instance/config'
import { Folders } from '../../src/workspace/projects/folders'
import { Projects } from '../../src/workspace/projects/projects'
import { Secrets } from '../../src/connections/secrets'
import { growingScansOf } from '../support/plans'
import { fakeAgents, fakeConnectors, repository, ROOMY } from '../support/support'

/*
 * Home opens at once on a store of any size (foundations.md, The UI is instant): what the window asks for as it opens
 * Home never reads the whole of a table that grows with every agent's turn. On the person's store of 3 GB, one such
 * read (the rules' count of what the sandbox stopped, which parsed every tool call's content) took 20 seconds a
 * project, on the runtime's one thread, and every call behind it waited a minute and a half
 * (tests/real/bigStore.test.ts times them on a store that size). How SQLite would read a statement doesn't depend on
 * how much is in the store, so this asks it of every statement those calls make, on a store with a little in it, and
 * refuses a scan of any of those (`growingScansOf`). The Rust is held to the same (apps/runtime/compare/threadPlans.test.ts).
 */
interface Ran {
  readonly sql: string
  readonly params: ReadonlyArray<unknown>
  readonly database: DatabaseSync
}

/** Every statement the store's connection runs while `on`, with what it was given, by the database it was made on. */
const recorder = () => {
  const made = new WeakMap<StatementSync, DatabaseSync>()
  const ran: Array<Ran> = []
  let on = false
  const database = DatabaseSync.prototype as unknown as { prepare: (sql: string, ...rest: Array<unknown>) => StatementSync }
  const prepare = database.prepare
  database.prepare = function (this: DatabaseSync, sql: string, ...rest: Array<unknown>) {
    const statement = prepare.call(this, sql, ...rest)
    made.set(statement, this)
    return statement
  }
  const statement = StatementSync.prototype as unknown as Record<string, (...args: Array<unknown>) => unknown>
  const originals = (['all', 'get', 'run', 'iterate'] as const).map((method) => {
    const original = statement[method]
    statement[method] = function (this: StatementSync, ...args: Array<unknown>) {
      const owner = made.get(this)
      if (on && owner !== undefined) ran.push({ sql: this.sourceSQL, params: args, database: owner })
      return original?.apply(this, args)
    }
    return [method, original] as const
  })
  return {
    ran,
    start: () => void (on = true),
    stop: () => void (on = false),
    restore: () => {
      database.prepare = prepare
      for (const [method, original] of originals) if (original !== undefined) statement[method] = original
    },
  }
}

/** Each part of how SQLite would read a statement that reads the whole of a growing table. */
const scansOf = (ran: Ran): ReadonlyArray<string> => {
  if (!/^\s*(WITH|SELECT)\b/i.test(ran.sql)) return []
  const plan = ran.database.prepare(`EXPLAIN QUERY PLAN ${ran.sql}`).all(...(ran.params as Array<never>)) as Array<{ detail: string }>
  return growingScansOf(ran.sql, plan)
}

/** The fake agents, OpenCode with a sign-in for each of its providers, whose last turns say whether each works. */
const providing = Layer.effect(
  Agents,
  Effect.map(Agents, ({ list }) =>
    Agents.from(
      list.map((entry) =>
        entry.definition.id === 'opencode'
          ? {
              ...entry,
              definition: {
                ...entry.definition,
                signIn: { ...entry.definition.signIn, providers: { read: () => [], of: (model: string) => model.split('/')[0] } },
              },
            }
          : entry,
      ),
    ),
  ),
).pipe(Layer.provide(fakeAgents()))

const command = () => ({ commandId: `cmd_${randomBytes(16).toString('hex')}` })

describe('what the window asks for as Home opens', () => {
  it.live('reads no growing table whole', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const root = mkdtempSync(join(tmpdir(), 'althar-scans-'))
        yield* Effect.addFinalizer(() => Effect.sync(() => rmSync(root, { recursive: true, force: true })))
        const recording = recorder()
        yield* Effect.addFinalizer(() => Effect.sync(recording.restore))
        const channel = new MessageChannel()
        yield* Effect.addFinalizer(() =>
          Effect.sync(() => {
            channel.port1.close()
            channel.port2.close()
          }),
        )
        const context = yield* Layer.build(
          services({
            database: ':memory:',
            worktreeRoot: join(root, 'worktrees'),
            accountsRoot: join(root, 'accounts'),
            appVersion: '0.0.0-test',
            deviceName: 'Test workspace',
            agents: providing,
            secrets: Secrets.memory(),
            connectors: fakeConnectors({}),
            busy: { machine: ROOMY },
            countdown: Duration.hours(1),
            storage: { profile: join(root, 'profile'), logs: join(root, 'logs') },
          }),
        )
        yield* Effect.forkScoped(
          Layer.launch(
            connection(
              emitterPort(channel.port1, (data) => data),
              { kind: 'window' },
            ),
          ).pipe(Effect.provideContext(context)),
        )
        const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
        const client = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
        const grant = yield* Context.get(context, Folders).allow(repository())
        const project = yield* client.OpenProject({ ...command(), grant })
        const title = 'Retry the payment call'
        const within = <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.provideContext(effect, context as Context.Context<R>)
        const task = yield* within(
          Effect.flatMap(Runtime.envelope('task.create', { projectId: project.id, title }), (envelope) =>
            Context.get(context, Projects).createTask({ envelope, projectId: project.id, title }),
          ),
        )

        recording.start()
        // As the window opens on Home: what it shows, and what it reads ahead for each project's tab and its composer.
        yield* Effect.all(
          [
            client.ListProjects(),
            client.GetHome({}),
            client.GetProjectRules({ projectId: project.id }),
            client.GetProjectPulse({ projectId: project.id }),
            client.ListPresets({}),
            client.ListPresets({ projectId: project.id }),
            client.Status({}),
            client.GetStorageSize({ place: 'profile', refresh: true }),
            client.GetLoad({}),
            client.GetWorkers({}),
            client.ListAgentCommands({ threadId: task.threadId, agentId: 'claude-code' }),
          ],
          { concurrency: 'unbounded' },
        )
        recording.stop()

        assert.isAbove(recording.ran.length, 0)
        const scans = [
          ...new Set(recording.ran.flatMap((ran) => scansOf(ran).map((scan) => `${scan}: ${ran.sql.replace(/\s+/g, ' ').slice(0, 300)}`))),
        ]
        assert.deepStrictEqual(scans, [])
      }),
    ),
  )
})

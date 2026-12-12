import { removeTreeSync } from '@althar/testing'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { AgentDefinition } from '@althar/provider-adapters'
import { fakeAgent, fakeAgentMain, type FakeAgentOptions } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Fiber, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { type AgentEntry, Agents } from '../../../src/store/instance/config'
import { EffortUnchanged, UnknownAgent } from '../../../src/kit/errors/errors'
import { Models, modelsOf, readsOf } from '../../../src/agents/models/models'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { Secrets } from '../../../src/connections/secrets'
import { Sessions } from '../../../src/sessions/sessions'
import { SignIns } from '../../../src/agents/accounts/signIns'
import { definition, fakeConnectors, items, repository, runtime, until } from '../../support/support'

const EFFORTS = [
  { id: 'low', name: 'Low' },
  { id: 'medium', name: 'Medium' },
  { id: 'high', name: 'High' },
]
const SMALL = { id: 'small', name: 'Small', description: 'Quick, for small things' }
const LARGE = { id: 'large', name: 'Large', description: 'The most capable' }

/** What the fake agent offers, once asked: two models, each with three efforts, starting at medium. */
const OFFERED = {
  models: [
    { ...SMALL, efforts: EFFORTS, effort: 'medium' },
    { ...LARGE, efforts: EFFORTS, effort: 'medium' },
  ],
}

/** What a session on the large model says: its efforts, and only the models of the others. */
const SEEN_ON_LARGE = {
  models: [
    { ...SMALL, efforts: [], effort: null },
    { ...LARGE, efforts: EFFORTS, effort: null },
  ],
}

/** A runtime whose only agent is Codex, each start of it given what `options` says then. */
const codexOnly = (database: string, options: () => FakeAgentOptions) =>
  Runtime.layer({
    database,
    worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
    appVersion: '0.0.0-test',
    deviceName: 'Test Mac',
    agents: Layer.succeed(
      Agents,
      Agents.from([{ definition: definition('codex'), transport: () => ({ _tag: 'InProcess', agent: fakeAgent(options()) }) }]),
    ),
    secrets: Secrets.memory(),
    connectors: fakeConnectors({}),
  })

/** A task's thread, for a session to run on. */
const thread = Effect.gen(function* () {
  const projects = yield* Projects
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  const created = yield* projects.createTask({
    envelope: yield* Runtime.envelope('task.create', {}),
    projectId: project.projectId,
    title: 'Retry the checkout',
  })
  return created.threadId
})

/** A runtime with these agents: `process` runs as a real process, and `missing` can't be started. */
const withAgents = (
  ids: ReadonlyArray<string>,
  define: (agentId: string) => AgentDefinition,
  fake: FakeAgentOptions = {},
  /** Anything else the runtime takes, such as where the models probe may start. */
  extra: Partial<Runtime.RuntimeLayerOptions> = {},
  /** Told the folder each agent is started in, as it is started. */
  starting: (cwd: string) => void = () => undefined,
) =>
  Runtime.layer({
    database: ':memory:',
    worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
    appVersion: '0.0.0-test',
    deviceName: 'Test Mac',
    ...extra,
    agents: Layer.succeed(
      Agents,
      Agents.from(
        ids.map((agentId): AgentEntry => ({
          definition: define(agentId),
          transport: (cwd) => {
            starting(cwd)
            return agentId === 'process'
              ? { _tag: 'Process', spec: { command: 'bun', args: [fakeAgentMain] }, cwd }
              : agentId === 'missing'
                ? { _tag: 'Process', spec: { command: 'althar-no-such-agent', args: [] }, cwd }
                : { _tag: 'InProcess', agent: fakeAgent(fake) }
          },
        })),
      ),
    ),
    secrets: Secrets.memory(),
    connectors: fakeConnectors({}),
  })

/**
 * A runtime with one agent, `grok`, that can't be started the first time it is asked (as one that isn't signed in yet
 * refuses), and starts as the fake agent every time after; its sign-in says what `signIn` holds.
 */
const failsFirst = (signIn: { says: boolean | undefined }, extra: Partial<Runtime.RuntimeLayerOptions> = {}) => {
  let started = 0
  const agent = definition('grok')
  return Runtime.layer({
    database: ':memory:',
    worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
    appVersion: '0.0.0-test',
    deviceName: 'Test Mac',
    ...extra,
    agents: Layer.succeed(
      Agents,
      Agents.from([
        {
          definition: { ...agent, signIn: { ...agent.signIn, read: () => signIn.says } },
          transport: (cwd) =>
            started++ === 0
              ? { _tag: 'Process', spec: { command: 'althar-no-such-agent', args: [] }, cwd }
              : { _tag: 'InProcess', agent: fakeAgent() },
        },
      ]),
    ),
    secrets: Secrets.memory(),
    connectors: fakeConnectors({}),
  })
}

const grokOf = (models: Models['Service']) => Effect.map(models.catalog, (all) => all.find((agent) => agent.agentId === 'grok'))

/** OpenCode's entry, as far as effort goes: it names the level that leaves a model at its own. */
const openCodeLike = (agentId: string): AgentDefinition => {
  const defined = definition(agentId)
  return agentId === 'opencode' ? { ...defined, options: { ...defined.options, ownEffort: 'default' } } : defined
}

describe('the models each agent offers', () => {
  it.live('asks again when an agent connection is replaced while the runtime stays open', () =>
    Effect.gen(function* () {
      const agents = yield* Agents
      const models = yield* Models
      const original = yield* until(models.catalog, (all) => all.every((one) => !one.probing))
      assert.deepStrictEqual(
        original[0]?.models.map((one) => one.id),
        ['small', 'large'],
      )
      const entry = yield* agents.get('example')
      agents.register?.({
        ...entry,
        transport: () => ({ _tag: 'InProcess', agent: fakeAgent({ models: [{ id: 'replacement', name: 'Replacement' }] }) }),
      })
      assert.isTrue((yield* models.catalog)[0]?.probing)
      const replaced = yield* until(models.catalog, (all) => all.every((one) => !one.probing))
      assert.deepStrictEqual(
        replaced[0]?.models.map((one) => one.id),
        ['replacement'],
      )
    }).pipe(Effect.provide(withAgents(['example'], definition))),
  )
  it.live('are asked of an agent never run, once, in the background, then known', () =>
    Effect.gen(function* () {
      const models = yield* Models
      const first = yield* models.catalog
      assert.deepStrictEqual(
        first.map((agent) => [agent.agentId, agent.probing, agent.models.length]),
        [
          ['claude-code', true, 0],
          ['codex', true, 0],
          ['opencode', true, 0],
        ],
      )
      const known = yield* until(models.catalog, (all) => all.every((agent) => !agent.probing))
      assert.deepStrictEqual(known[0], {
        agentId: 'claude-code',
        ...OFFERED,
        model: 'small',
        effort: 'medium',
        defaults: [],
        blocked: [],
        off: false,
        paused: false,
        probing: false,
        images: true,
      })
      // Asking left nothing behind: no session was recorded for it.
      const sql = yield* SqlClient.SqlClient
      assert.lengthOf(yield* sql`SELECT id FROM provider_sessions`, 0)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('starts the models probe in the folder it is told, for a copy that lives outside the sandbox', () => {
    // A folder that isn't there yet, as a Flatpak gives it: the probe makes it, and starts the agent there.
    const probeRoot = join(mkdtempSync(join(tmpdir(), 'althar-probe-')), 'probe')
    return Effect.gen(function* () {
      const models = yield* Models
      const known = yield* until(models.catalog, (all) => all.every((agent) => !agent.probing))
      assert.isTrue(existsSync(probeRoot))
      assert.deepStrictEqual(known[0]?.models.map((model) => model.id).toSorted(), ['large', 'small'])
    }).pipe(Effect.provide(withAgents(['process'], (agentId) => definition(agentId), {}, { probeRoot })))
  })

  it.live('are read from an agent’s latest session until it is asked, with what it was set to', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const models = yield* Models
      const threadId = yield* thread
      yield* sessions.start({ threadId, agentId: 'codex', model: 'large', effort: 'high' })
      const codex = () => Effect.map(models.catalog, (all) => all.find((agent) => agent.agentId === 'codex'))
      assert.deepStrictEqual(yield* codex(), {
        agentId: 'codex',
        ...SEEN_ON_LARGE,
        model: 'large',
        effort: 'high',
        defaults: [],
        blocked: [],
        off: false,
        paused: false,
        probing: true,
        images: true,
      })
      const [asked] = yield* until(
        Effect.map(models.catalog, (all) => all.filter((agent) => agent.agentId === 'codex')),
        (found) => found[0]?.probing === false,
      )
      assert.deepStrictEqual(asked, {
        agentId: 'codex',
        ...OFFERED,
        model: 'large',
        effort: 'high',
        defaults: [],
        blocked: [],
        off: false,
        paused: false,
        probing: false,
        images: true,
      })
      // Changed while it runs, it says what it is on now.
      yield* sessions.setModel({ threadId, model: 'small' })
      yield* sessions.setEffort({ threadId, effort: 'low' })
      assert.deepStrictEqual([(yield* codex())?.model, (yield* codex())?.effort], ['small', 'low'])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('are asked again of an agent whose latest session was kept without their names', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const models = yield* Models
      const sql = yield* SqlClient.SqlClient
      const threadId = yield* thread
      yield* sessions.start({ threadId, agentId: 'codex', model: 'large', effort: 'high' })
      // As a session started before Althar kept the names recorded it: values alone.
      const [row] = yield* sql<{ id: string; config: string }>`SELECT id, config FROM provider_sessions WHERE agent_id = 'codex'`
      const config = JSON.parse(row?.config ?? '{}') as { options: Array<Record<string, unknown>> }
      const bare = { ...config, options: config.options.map(({ choices: _, ...option }) => option) }
      yield* sql`UPDATE provider_sessions SET config = ${JSON.stringify(bare)} WHERE id = ${row?.id ?? ''}`
      const codex = () => Effect.map(models.catalog, (all) => all.find((agent) => agent.agentId === 'codex'))
      const first = yield* codex()
      assert.deepStrictEqual([first?.probing, first?.models.map((model) => model.name), first?.model], [true, ['small', 'large'], 'large'])
      // Named once it has said, and still on what its session was set to.
      const [named] = yield* until(
        Effect.map(models.catalog, (all) => all.filter((agent) => agent.agentId === 'codex')),
        (found) => found[0]?.probing === false,
      )
      assert.deepStrictEqual(named, {
        agentId: 'codex',
        ...OFFERED,
        model: 'large',
        effort: 'high',
        defaults: [],
        blocked: [],
        off: false,
        paused: false,
        probing: false,
        images: true,
      })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('are asked again each launch: a model the agent offers since its latest session is there', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const models = yield* Models
      const sql = yield* SqlClient.SqlClient
      const threadId = yield* thread
      yield* sessions.start({ threadId, agentId: 'codex', model: 'small', effort: 'high' })
      // As an older version of the agent recorded it: without its newest model.
      const [row] = yield* sql<{ id: string; config: string }>`SELECT id, config FROM provider_sessions WHERE agent_id = 'codex'`
      const config = JSON.parse(row?.config ?? '{}') as {
        options: Array<{ category?: string; choices?: Array<{ value: string }>; values?: Array<string> }>
      }
      const older = {
        ...config,
        options: config.options.map((option) =>
          option.category === 'model'
            ? {
                ...option,
                values: option.values?.filter((value) => value !== 'large'),
                choices: option.choices?.filter((choice) => choice.value !== 'large'),
              }
            : option,
        ),
      }
      yield* sql`UPDATE provider_sessions SET config = ${JSON.stringify(older)} WHERE id = ${row?.id ?? ''}`
      const codex = Effect.map(models.catalog, (all) => all.filter((agent) => agent.agentId === 'codex'))
      const [first] = yield* codex
      assert.deepStrictEqual([first?.probing, first?.models.map((model) => model.id)], [true, ['small']])
      const [asked] = yield* until(codex, (found) => found[0]?.probing === false)
      assert.deepStrictEqual([asked?.models.map((model) => model.id), asked?.model], [['small', 'large'], 'small'])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('offer a model a session offers after the agent was asked, as Codex’s own older list leaves it out', () => {
    // Asked, and started again later, it answers with its own older list, as Codex does where OpenAI's doesn't come in time.
    let started = 0
    const older = { models: [{ id: SMALL.id, name: SMALL.name }] }
    return Effect.gen(function* () {
      const models = yield* Models
      const sessions = yield* Sessions
      const codex = Effect.map(models.catalog, (all) => all.filter((agent) => agent.agentId === 'codex'))
      const [asked] = yield* until(codex, (found) => found[0]?.probing === false)
      assert.deepStrictEqual(
        asked?.models.map((model) => model.id),
        ['small'],
      )
      // A session reached OpenAI: its newer model is offered from then on, not only from the next launch.
      yield* sessions.start({ threadId: yield* thread, agentId: 'codex', model: 'small' })
      const [later] = yield* codex
      assert.deepStrictEqual(
        later?.models.map((model) => model.id),
        ['large', 'small'],
      )
      // One more on the older list hides it again for nothing.
      yield* sessions.start({ threadId: yield* thread, agentId: 'codex', model: 'small' })
      const [after] = yield* codex
      assert.deepStrictEqual(
        after?.models.map((model) => model.id),
        ['large', 'small'],
      )
    }).pipe(
      Effect.provide(
        Runtime.layer({
          database: ':memory:',
          worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
          appVersion: '0.0.0-test',
          deviceName: 'Test Mac',
          agents: Layer.succeed(
            Agents,
            Agents.from([
              {
                definition: definition('codex'),
                transport: () => ({ _tag: 'InProcess', agent: fakeAgent(started++ === 1 ? {} : older) }),
              },
            ]),
          ),
          secrets: Secrets.memory(),
          connectors: fakeConnectors({}),
        }),
      ),
    )
  })

  it.live('keep a model the sessions of the day before offered where a restart’s asking gets the older list', () => {
    const database = join(mkdtempSync(join(tmpdir(), 'althar-models-')), 'althar.sqlite')
    const older = { models: [{ id: SMALL.id, name: SMALL.name }] }
    const codex = Effect.flatMap(Models, (models) => Effect.map(models.catalog, (all) => all.filter((agent) => agent.agentId === 'codex')))
    return Effect.gen(function* () {
      // The launch before: its session reached OpenAI, on the newer model, and a turn on it went through.
      yield* Effect.gen(function* () {
        yield* until(codex, (found) => found[0]?.probing === false)
        const threadId = yield* thread
        yield* (yield* Sessions).start({ threadId, agentId: 'codex', model: 'large' })
        const sql = yield* SqlClient.SqlClient
        yield* until(sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`, (rows) =>
          rows.some((row) => row.state === 'completed'),
        )
      }).pipe(Effect.provide(codexOnly(database, () => ({}))))
      // Started again, Codex answers the asking with its older list; the session of a moment ago still says what it offers.
      const [asked] = yield* until(codex, (found) => found[0]?.probing === false).pipe(Effect.provide(codexOnly(database, () => older)))
      assert.deepStrictEqual(
        asked?.models.map((model) => model.id),
        ['large', 'small'],
      )
    })
  })

  it('never pass a session still starting, whenever it says its settings, as the next read’s start', () => {
    const at = Date.parse('2026-11-21T20:00:00.000Z')
    const iso = (ms: number) => new Date(ms).toISOString()
    const later = { from: iso(at - 86_400_000), read: new Map<string, string>() }
    const slow = { id: 'a', startedAt: iso(at) }
    const said = { id: 'b', startedAt: iso(at + 120_000), said: 1, starting: 0 }
    // Whatever the slow one is as the read is made, starting or said or given up, it is read, or the next read starts at it.
    for (const [state, row] of [
      ['starting', { ...slow, said: 0, starting: 1 }],
      ['said', { ...slow, said: 1, starting: 0 }],
    ] as const) {
      const { unread, from } = readsOf([row, said], later)
      assert.isTrue(unread.some((one) => one.id === 'a') || from <= slow.startedAt, state)
    }
    // Given up before it said anything, it says nothing more, and the read moves on to a minute before the latest.
    assert.strictEqual(readsOf([{ ...slow, said: 0, starting: 0 }, said], later).from, iso(at + 60_000))
    // Nothing new said: it starts where it did.
    assert.strictEqual(readsOf([{ ...slow, said: 0, starting: 1 }], later).from, later.from)
  })

  it.live('read a session that says its settings after a later one did, and one started in the same millisecond', () => {
    const older = { models: [{ id: SMALL.id, name: SMALL.name }] }
    const offering = (ids: ReadonlyArray<string>) =>
      JSON.stringify({
        options: [
          {
            id: 'model',
            name: 'Model',
            category: 'model',
            type: 'select',
            currentValue: ids[0],
            values: ids,
            choices: ids.map((id) => ({ value: id, name: id.toUpperCase() })),
          },
        ],
      })
    return Effect.gen(function* () {
      const models = yield* Models
      const sql = yield* SqlClient.SqlClient
      const codex = Effect.map(models.catalog, (all) => all.filter((agent) => agent.agentId === 'codex'))
      const offered = Effect.map(codex, (found) => found[0]?.models.map((model) => model.id))
      yield* until(codex, (found) => found[0]?.probing === false)
      const threadId = yield* thread
      const [where] = yield* sql<{ projectId: string }>`SELECT project_id FROM threads WHERE id = ${threadId}`
      const at = Date.now() + 1000
      const session = (id: string, startedAt: number, config: string, state: string) =>
        sql`INSERT INTO provider_sessions ${sql.insert({
          id,
          projectId: where!.projectId,
          threadId,
          agentId: 'codex',
          config,
          state,
          startedAt: new Date(startedAt).toISOString(),
        })}`
      // A slow session made first says nothing yet; one made two minutes after it, past the read's margin, has said its
      // settings, and is read.
      yield* session(`sess_${'a'.repeat(32)}`, at, '{}', 'starting')
      yield* session(`sess_${'b'.repeat(32)}`, at + 120_000, offering(['small']), 'completed')
      assert.deepStrictEqual(yield* offered, ['small'])
      // The first says its settings once it has started: what it offers counts, though a later one was read before it.
      yield* sql`UPDATE provider_sessions SET config = ${offering(['small', 'large'])}, state = 'completed' WHERE id = ${`sess_${'a'.repeat(32)}`}`
      assert.deepStrictEqual(yield* offered, ['large', 'small'])
      // One made in the same millisecond as one read already is read too.
      yield* session(`sess_${'c'.repeat(32)}`, at + 120_000, offering(['small', 'huge']), 'completed')
      assert.sameMembers((yield* offered) ?? [], ['huge', 'large', 'small'])
    }).pipe(Effect.provide(codexOnly(':memory:', () => older)))
  })

  it.live('aren’t asked of an agent that is signed out, nor again of one that couldn’t say', () =>
    Effect.gen(function* () {
      const models = yield* Models
      yield* models.catalog
      const settled = yield* until(models.catalog, (all) => all.every((agent) => !agent.probing))
      assert.deepStrictEqual(
        settled.map((agent) => [agent.agentId, agent.models.length]),
        [
          ['claude-code', 2],
          ['codex', 0],
          ['missing', 0],
        ],
      )
      // Asked once a launch: the one that couldn't start isn't asked again.
      assert.isFalse((yield* models.catalog).some((agent) => agent.probing))
    }).pipe(Effect.provide(withAgents(['claude-code', 'codex', 'missing'], (agentId) => definition(agentId, ['codex'])))),
  )

  it.live('are asked again of an agent that couldn’t say, once it is found signed in', () => {
    const signIn: { says: boolean | undefined } = { says: undefined }
    return Effect.gen(function* () {
      const models = yield* Models
      // Its sign-in can't tell yet, so it is asked, and refuses.
      yield* models.catalog
      const refused = yield* until(grokOf(models), (agent) => agent?.probing === false)
      assert.lengthOf(refused?.models ?? [], 0)
      assert.isFalse((yield* grokOf(models))?.probing)
      // The person signs in: found signed in, it is asked again at the next read, and says.
      signIn.says = true
      yield* (yield* SignIns).of('grok', true)
      const known = yield* until(grokOf(models), (agent) => agent?.probing === false && agent.models.length > 0)
      assert.deepStrictEqual(
        known?.models.map((model) => model.id),
        ['small', 'large'],
      )
    }).pipe(Effect.provide(failsFirst(signIn)))
  })

  it.live('are asked again of an agent that couldn’t say, a while on', () =>
    Effect.gen(function* () {
      const models = yield* Models
      yield* models.catalog
      const refused = yield* until(grokOf(models), (agent) => agent?.probing === false)
      assert.lengthOf(refused?.models ?? [], 0)
      // Not at once: a read straight after doesn't start it again.
      assert.isFalse((yield* grokOf(models))?.probing)
      yield* Effect.sleep(Duration.millis(400))
      const known = yield* until(grokOf(models), (agent) => agent?.probing === false && agent.models.length > 0)
      assert.lengthOf(known?.models ?? [], 2)
    }).pipe(Effect.provide(failsFirst({ says: true }, { modelsAgain: Duration.millis(300) }))),
  )

  it.live('starts one probe while several model catalogs are read at once', () =>
    Effect.gen(function* () {
      const models = yield* Models
      const sql = yield* SqlClient.SqlClient
      yield* Effect.all(
        Array.from({ length: 8 }, () => models.catalog),
        { concurrency: 'unbounded' },
      )
      yield* until(
        sql<{ count: number; active: number | null }>`
          SELECT COUNT(*) AS count, SUM(CASE WHEN state IN ('launching', 'running') THEN 1 ELSE 0 END) AS active
          FROM processes WHERE purpose = 'probe'`,
        (rows) => (rows[0]?.count ?? 0) > 0 && rows[0]?.active === 0,
      )
      const [rows] = yield* sql<{ count: number }>`SELECT COUNT(*) AS count FROM processes WHERE purpose = 'probe'`
      assert.strictEqual(rows?.count, 1)
    }).pipe(Effect.provide(withAgents(['process'], (agentId) => definition(agentId)))),
  )

  it.live('does not start a probe from a sign-in check forgotten while pending', () => {
    const folder = mkdtempSync(join(tmpdir(), 'althar-model-sign-in-'))
    const gates = [0, 1].map((attempt) => ({
      started: join(folder, `started-${attempt}`),
      release: join(folder, `release-${attempt}`),
      finished: join(folder, `finished-${attempt}`),
    }))
    const waitForRelease =
      'const fs = require("node:fs"); const [started, release, finished] = process.argv.slice(1); ' +
      'fs.writeFileSync(started, ""); ' +
      'while (!fs.existsSync(release)) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 5); ' +
      'fs.writeFileSync(finished, ""); console.log(process.env.FAKE_HOME)'
    let checks = 0
    const define = (agentId: string): AgentDefinition => {
      const agent = definition(agentId)
      return {
        ...agent,
        signIn: {
          ...agent.signIn,
          status: () => {
            const gate = gates[checks++]
            if (gate === undefined) throw new Error('Unexpected extra sign-in check')
            return { command: process.execPath, args: ['-e', waitForRelease, gate.started, gate.release, gate.finished] }
          },
        },
      }
    }
    const fileExists = (path: string) =>
      Effect.map(
        Effect.sync(() => existsSync(path)),
        (exists) => [exists],
      )

    return Effect.gen(function* () {
      const models = yield* Models
      const sql = yield* SqlClient.SqlClient
      const first = yield* Effect.forkChild(models.catalog)
      yield* until(fileExists(gates[0]!.started), (rows) => rows[0] === true)

      yield* models.forget('process')
      const second = yield* Effect.forkChild(models.catalog)
      yield* until(fileExists(gates[1]!.started), (rows) => rows[0] === true)

      writeFileSync(gates[0]!.release, '')
      yield* Fiber.join(first)
      writeFileSync(gates[1]!.release, '')
      yield* Fiber.join(second)

      yield* until(
        sql<{ count: number; active: number | null }>`
          SELECT COUNT(*) AS count, SUM(CASE WHEN state IN ('launching', 'running') THEN 1 ELSE 0 END) AS active
          FROM processes WHERE purpose = 'probe'`,
        (rows) => (rows[0]?.count ?? 0) > 0 && rows[0]?.active === 0,
      )
      const [rows] = yield* sql<{ count: number }>`SELECT COUNT(*) AS count FROM processes WHERE purpose = 'probe'`
      assert.strictEqual(checks, 2)
      assert.strictEqual(rows?.count, 1)
    }).pipe(
      Effect.ensuring(Effect.sync(() => gates.forEach((gate) => writeFileSync(gate.release, '')))),
      Effect.provide(withAgents(['process'], define)),
    )
  })

  it.live('record the process asking starts, as any agent’s, ended once asked', () =>
    Effect.gen(function* () {
      const models = yield* Models
      const sql = yield* SqlClient.SqlClient
      // Read twice at once, as the coordinator and the model picker can: each agent is asked once all the same.
      yield* Effect.all([models.catalog, models.catalog], { concurrency: 'unbounded' })
      const [asked] = yield* until(models.catalog, (all) => all.every((agent) => !agent.probing))
      assert.strictEqual(asked?.models.length, 2)
      const processes = yield* sql<{
        purpose: string
        state: string
        executable: string
        pid: number | null
        providerSessionId: string | null
      }>`
        SELECT purpose, state, executable, pid, provider_session_id FROM processes ORDER BY executable`
      assert.deepStrictEqual(
        processes.map((process) => [process.purpose, process.state, process.executable, process.pid !== null, process.providerSessionId]),
        [
          ['probe', 'unknown', 'althar-no-such-agent', false, null],
          ['probe', 'exited', 'bun', true, null],
        ],
      )
      // A default is for an agent Althar has.
      assert.instanceOf(yield* Effect.flip(models.setDefaultEffort({ agentId: 'cursor', model: 'm', effort: 'high' })), UnknownAgent)
    }).pipe(Effect.provide(withAgents(['process', 'missing'], (agentId) => definition(agentId)))),
  )

  // Windows holds the folder an agent ran in a moment after it has gone; here, the first folder keeps something it can't remove.
  it.live.skipIf(process.platform === 'win32' || process.getuid?.() === 0)(
    'are asked once all the same where the folder asking ran in can’t be removed yet, and keep what it found',
    () => {
      const probeRoot = mkdtempSync(join(tmpdir(), 'althar-probe-'))
      const held: Array<string> = []
      const hold = (cwd: string) => {
        if (held.length > 0) return
        const locked = join(cwd, 'held')
        mkdirSync(locked)
        writeFileSync(join(locked, 'open'), '')
        chmodSync(locked, 0o555)
        held.push(locked)
      }
      return Effect.gen(function* () {
        const models = yield* Models
        const sql = yield* SqlClient.SqlClient
        yield* models.catalog
        const [asked] = yield* until(models.catalog, (all) => all.every((agent) => !agent.probing))
        assert.deepStrictEqual(asked?.models.map((model) => model.id).toSorted(), ['large', 'small'])
        const processes = yield* sql<{ purpose: string; state: string }>`SELECT purpose, state FROM processes`
        assert.deepStrictEqual(
          processes.map((process) => [process.purpose, process.state]),
          [['probe', 'exited']],
        )
      }).pipe(
        Effect.provide(withAgents(['process'], (agentId) => definition(agentId), {}, { probeRoot }, hold)),
        Effect.ensuring(
          Effect.sync(() => {
            for (const locked of held) chmodSync(locked, 0o755)
            removeTreeSync(probeRoot)
          }),
        ),
      )
    },
  )

  it('read settings kept before they had names, by their values', () => {
    const read = modelsOf(definition('codex'), [
      { id: 'model', name: 'Model', category: 'model', type: 'select', currentValue: 'large', values: ['small', 'large'] } as never,
      { id: 'effort', name: 'Effort', category: 'thought_level', type: 'select', currentValue: true, values: [], choices: [] },
    ])
    assert.deepStrictEqual(read.models, [
      { id: 'small', name: 'small', description: null, efforts: [], effort: null },
      { id: 'large', name: 'large', description: null, efforts: [], effort: null },
    ])
    assert.deepStrictEqual([read.model, read.effort], ['large', null])
    // An agent that names no effort option has its thought level found by category.
    const unnamed = modelsOf({ ...definition('opencode'), options: { mode: 'mode', model: 'model' } }, [
      {
        id: 'model',
        name: 'Model',
        category: 'model',
        type: 'select',
        currentValue: 'm',
        values: ['m'],
        choices: [{ value: 'm', name: 'M' }],
      },
      {
        id: 'level',
        name: 'Level',
        category: 'thought_level',
        type: 'select',
        currentValue: 'deep',
        values: ['deep'],
        choices: [{ value: 'deep', name: 'Deep' }],
      },
    ])
    assert.deepStrictEqual(unnamed.models[0]?.efforts, [{ id: 'deep', name: 'Deep' }])
  })

  it.live('are read of a model the agent fails to be put on once, as Claude Code does now and then', () =>
    Effect.gen(function* () {
      const models = yield* Models
      yield* models.catalog
      const [asked] = yield* until(models.catalog, (all) => all.every((agent) => !agent.probing))
      assert.deepStrictEqual(asked?.models, OFFERED.models)
    }).pipe(Effect.provide(withAgents(['codex'], (agentId) => definition(agentId), { failsOnce: ['large'] }))),
  )

  it.live('have efforts of their own, as the agent says once a session is on each, and some none', () =>
    Effect.gen(function* () {
      const models = yield* Models
      yield* models.catalog
      const known = yield* until(models.catalog, (all) => all.every((agent) => !agent.probing))
      const levels = (...ids: ReadonlyArray<string>) => ids.map((id) => ({ id, name: id.charAt(0).toUpperCase() + id.slice(1) }))
      const offered = (agentId: string) =>
        known.find((agent) => agent.agentId === agentId)?.models.map((model) => [model.id, model.efforts, model.effort])
      // Put on a model, OpenCode takes its first level; Althar puts it on the model's own, `default`, where it names that.
      assert.deepStrictEqual(offered('opencode'), [
        ['small', [], null],
        ['large', levels('low', 'high', 'default'), 'default'],
        ['huge', levels('high', 'max', 'default'), 'default'],
      ])
      assert.deepStrictEqual(offered('codex'), [
        ['small', [], null],
        ['large', levels('low', 'high', 'default'), 'low'],
        ['huge', levels('high', 'max', 'default'), 'high'],
      ])
      // What it is on is the model it started on, not the last one it was put on.
      assert.deepStrictEqual(
        known.map((agent) => [agent.agentId, agent.model, agent.effort]),
        [
          ['codex', 'small', null],
          ['opencode', 'small', null],
        ],
      )
    }).pipe(Effect.provide(withAgents(['codex', 'opencode'], openCodeLike, { variants: true }))),
  )
})

describe('how hard an agent thinks', () => {
  it.live('starts at the person’s default for the model, unless the plan or the person picks another', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const models = yield* Models
      const sql = yield* SqlClient.SqlClient
      yield* models.setDefaultEffort({ agentId: 'codex', model: 'large', effort: 'high' })
      yield* models.setDefaultEffort({ agentId: 'codex', model: 'large', effort: 'low' })
      yield* models.setDefaultEffort({ agentId: 'codex', model: 'small', effort: 'high' })
      const codex = (yield* models.catalog).find((agent) => agent.agentId === 'codex')
      assert.deepStrictEqual(codex?.defaults, [
        { model: 'large', effort: 'low' },
        { model: 'small', effort: 'high' },
      ])
      const effortOf = (threadId: string) =>
        Effect.map(
          sql<{ effort: string | null }>`SELECT effort FROM provider_sessions WHERE thread_id = ${threadId}`,
          (rows) => rows[0]?.effort,
        )
      // On the model it names, on the one the agent starts on, and with an effort of its own.
      const named = yield* thread
      yield* sessions.start({ threadId: named, agentId: 'codex', model: 'large' })
      const own = yield* thread
      yield* sessions.start({ threadId: own, agentId: 'codex' })
      const picked = yield* thread
      yield* sessions.start({ threadId: picked, agentId: 'codex', model: 'large', effort: 'medium' })
      assert.deepStrictEqual([yield* effortOf(named), yield* effortOf(own), yield* effortOf(picked)], ['low', 'high', 'medium'])
      // Another agent's models have defaults of their own.
      const other = yield* thread
      yield* sessions.start({ threadId: other, agentId: 'claude-code', model: 'large' })
      assert.strictEqual(yield* effortOf(other), 'medium')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps the models the person switched off, and switches them on again', () =>
    Effect.gen(function* () {
      const models = yield* Models
      const blockedOf = (agentId: string) => Effect.map(models.catalog, (all) => all.find((agent) => agent.agentId === agentId)?.blocked)
      yield* models.setModelBlocked({ agentId: 'codex', model: 'small', blocked: true })
      yield* models.setModelBlocked({ agentId: 'codex', model: 'small', blocked: true })
      yield* models.setModelBlocked({ agentId: 'codex', model: 'large', blocked: true })
      assert.deepStrictEqual(yield* blockedOf('codex'), ['large', 'small'])
      assert.deepStrictEqual(yield* blockedOf('claude-code'), [])
      yield* models.setModelBlocked({ agentId: 'codex', model: 'large', blocked: false })
      assert.deepStrictEqual(yield* blockedOf('codex'), ['small'])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is set as a session starts, changed in it, and says so', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const threadId = yield* thread
      yield* sessions.start({ threadId, agentId: 'claude-code', effort: 'high' })
      const effort = () =>
        Effect.map(
          sql<{ effort: string | null }>`SELECT effort FROM provider_sessions WHERE thread_id = ${threadId}`,
          (rows) => rows[0]?.effort,
        )
      assert.strictEqual(yield* effort(), 'high')
      yield* sessions.setEffort({ threadId, effort: 'low' })
      assert.strictEqual(yield* effort(), 'low')
      const said = (yield* items(threadId))
        .filter((item) => item.kind === 'notice')
        .map((item) => (item.content as { title: string }).title)
      assert.include(said, 'Effort changed to low.')
      // One the agent doesn't offer leaves it as it was, and says why.
      assert.instanceOf(yield* Effect.flip(sessions.setEffort({ threadId, effort: 'ludicrous' })), EffortUnchanged)
      assert.strictEqual(yield* effort(), 'low')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('can’t be set for an agent that offers no choice of it', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const threadId = yield* thread
      yield* sessions.start({ threadId, agentId: 'opencode', effort: 'high' })
      const refused = yield* Effect.flip(sessions.setEffort({ threadId, effort: 'high' }))
      assert.instanceOf(refused, EffortUnchanged)
      assert.strictEqual(refused.summary, 'It offers no choice of effort.')
    }).pipe(
      Effect.provide(
        withAgents(['opencode'], (agentId) => {
          const { effort: _, ...options } = definition(agentId).options
          return { ...definition(agentId), options }
        }),
      ),
    ),
  )

  it.live('starts at the model’s own where the agent would start it at its first, and is kept across models that offer it', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const models = yield* Models
      const sql = yield* SqlClient.SqlClient
      const effortOf = (threadId: string) =>
        Effect.map(
          sql<{ effort: string | null }>`SELECT effort FROM provider_sessions WHERE thread_id = ${threadId}`,
          (rows) => rows[0]?.effort,
        )
      // A model without levels has none to set; one with levels starts at its own, not its first.
      const plain = yield* thread
      yield* sessions.start({ threadId: plain, agentId: 'opencode' })
      const large = yield* thread
      yield* sessions.start({ threadId: large, agentId: 'opencode', model: 'large' })
      assert.deepStrictEqual([yield* effortOf(plain), yield* effortOf(large)], [null, 'default'])
      assert.instanceOf(yield* Effect.flip(sessions.setEffort({ threadId: plain, effort: 'high' })), EffortUnchanged)
      // Put on another model, it keeps an effort that model offers, though the agent would move it to its first.
      yield* sessions.setModel({ threadId: large, model: 'huge' })
      assert.strictEqual(yield* effortOf(large), 'default')
      // One the model doesn't offer gives way to the person's default for it, or else its own.
      yield* sessions.setEffort({ threadId: large, effort: 'max' })
      yield* models.setDefaultEffort({ agentId: 'opencode', model: 'large', effort: 'high' })
      yield* sessions.setModel({ threadId: large, model: 'large' })
      yield* sessions.setModel({ threadId: plain, model: 'huge' })
      assert.deepStrictEqual([yield* effortOf(large), yield* effortOf(plain)], ['high', 'default'])
    }).pipe(Effect.provide(withAgents(['opencode'], openCodeLike, { variants: true }))),
  )

  it.live('stays at the agent’s own when the effort asked for isn’t offered', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const threadId = yield* thread
      yield* sessions.start({ threadId, agentId: 'opencode', effort: 'ludicrous' })
      const [row] = yield* sql<{ effort: string | null }>`SELECT effort FROM provider_sessions WHERE thread_id = ${threadId}`
      assert.strictEqual(row?.effort, 'medium')
    }).pipe(Effect.provide(runtime())),
  )
})

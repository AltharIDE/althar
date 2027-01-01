import { randomBytes } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort, type ThreadItem, type ThreadSnapshot } from '@althar/contracts'
import { type FakeAgentOptions, played, type Script, script } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Context, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'
import { until } from '@althar/testing/effect'

import { connection, services } from '../../../src/api/api'
import { Secrets } from '../../../src/connections/secrets'
import { Folders } from '../../../src/workspace/projects/folders'

import { fakeAgents, fakeConnectors, repository } from '../../support/support'

/*
 * What the person sends now while a lead works (`interrupt_and_continue`) is said in the turn it is at, where its agent
 * takes words into a turn (turns/steering.ts): the turn goes on and answers them, with them given in its own delivery.
 * Where the agent says no turn could take them, or doesn't steer, the turn is stopped and the next says them, as before.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

/** The runtime serving the API on one end of a channel and a client on the other, its agents played as `agent` scripts them. */
const connected = (agent: Script, options: FakeAgentOptions) =>
  Effect.gen(function* () {
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    const context = yield* Layer.build(
      services({
        database: ':memory:',
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: fakeAgents({ ...options, script: agent }),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        accountsRoot: mkdtempSync(join(tmpdir(), 'althar-accounts-')),
        artifactsRoot: mkdtempSync(join(tmpdir(), 'althar-artifacts-')),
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
    return { client, grant: (path: string) => Context.get(context, Folders).allow(path), sql: Context.get(context, SqlClient.SqlClient) }
  })

const idle = (thread: ThreadSnapshot) => thread.session !== null && !thread.session.turnRunning
const said = (items: ReadonlyArray<ThreadItem>) => items.flatMap((item) => (item.kind === 'agent_message' ? [item.content.text] : []))
/** What the thread shows, in its order: the agent's words and the person's. */
const shown = (items: ReadonlyArray<ThreadItem>) =>
  items.flatMap((item) => (item.kind === 'agent_message' || item.kind === 'user_message' ? [item.content.text] : []))

const ALSO = 'Also check the tests.'

/**
 * A task whose lead, on this agent, is at its first turn, having said `first`; the person queueing `queued` for after it,
 * and then sending `ALSO` now.
 */
const sentNow = (setup: Effect.Success<ReturnType<typeof connected>>, agentId: string, first: string, queued?: string) =>
  Effect.gen(function* () {
    const { client, grant } = setup
    const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
    const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Fix the layout' })
    yield* client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId })
    yield* until(client.GetThread({ threadId: task.threadId }), (thread) => said(thread.items).includes(first))
    if (queued !== undefined)
      yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: queued, disposition: 'after_current' })
    yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: ALSO, disposition: 'interrupt_and_continue' })
    return task.threadId
  })

/** Each turn of the thread, in order, with how it ended and what the person said in it. */
const turnsOf = (sql: SqlClient.SqlClient, threadId: string) =>
  Effect.gen(function* () {
    const turns = yield* sql<{ id: string; state: string }>`
      SELECT id, state FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY requested_at, rowid`
    const given = yield* sql<{ deliveryId: string; body: string; state: string }>`
      SELECT di.delivery_id, i.body, i.state FROM turn_delivery_inputs di JOIN user_inputs i ON i.id = di.user_input_id
      WHERE i.thread_id = ${threadId} ORDER BY di.position`
    return turns.map((turn) => ({
      state: turn.state,
      said: given.filter((input) => input.deliveryId === turn.id).map((input) => [input.body, input.state]),
    }))
  })

describe('what is sent now, while an agent works', () => {
  it.live('is said in the turn running where its agent takes it, which goes on and answers it', () => {
    const agent = script({ lead: [[{ say: 'Reading the code.' }, { steered: 'takes' }, { say: 'Checked the tests too.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const setup = yield* connected(agent, { steers: true })
        const threadId = yield* sentNow(setup, 'claude-code', 'Reading the code.')
        const thread = yield* until(
          setup.client.GetThread({ threadId }),
          (value) => idle(value) && said(value.items).includes('Checked the tests too.'),
        )
        played(agent)
        // Told in the turn it was at, as it worked, and never again: no other turn, and that one ran to its end.
        assert.deepStrictEqual(
          agent.given.slice(1).map((given) => [given.prompt, given.steered]),
          [[`The person says this as you work:\n\n${ALSO}\n\nTake it into account, and carry on with the task.`, true]],
        )
        assert.deepStrictEqual(yield* turnsOf(setup.sql, threadId), [{ state: 'completed', said: [[ALSO, 'delivered']] }])
        // Shown where the agent read it: after what it said before, before what it said after.
        const order = shown(thread.items)
        assert.isBelow(order.indexOf('Reading the code.'), order.indexOf(ALSO))
        assert.isBelow(order.indexOf(ALSO), order.indexOf('Checked the tests too.'))
      }),
    )
  })

  it.live('takes what waited for the turn to end with it, in the order it was sent', () => {
    const agent = script({ lead: [[{ say: 'Reading the code.' }, { steered: 'takes' }, { say: 'Checked the tests too.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const setup = yield* connected(agent, { steers: true })
        const threadId = yield* sentNow(setup, 'claude-code', 'Reading the code.', 'Then run the linter.')
        yield* until(setup.client.GetThread({ threadId }), (value) => idle(value) && said(value.items).includes('Checked the tests too.'))
        played(agent)
        assert.deepStrictEqual(
          agent.given.slice(1).map((given) => [given.prompt, given.steered]),
          [
            [
              `The person says this as you work:\n\nThen run the linter.\n\n${ALSO}\n\nTake it into account, and carry on with the task.`,
              true,
            ],
          ],
        )
        assert.deepStrictEqual(yield* turnsOf(setup.sql, threadId), [
          {
            state: 'completed',
            said: [
              ['Then run the linter.', 'delivered'],
              [ALSO, 'delivered'],
            ],
          },
        ])
      }),
    )
  })

  it.live('waits for the next turn, its turn stopped, where the agent says no turn could take it', () => {
    const agent = script({
      lead: [[{ say: 'Reading the code.' }, { steered: 'refuses' }, { say: 'Done reading.' }], [{ say: 'Checked the tests too.' }]],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const setup = yield* connected(agent, { steers: true })
        const threadId = yield* sentNow(setup, 'claude-code', 'Reading the code.')
        yield* until(setup.client.GetThread({ threadId }), (value) => idle(value) && said(value.items).includes('Checked the tests too.'))
        played(agent)
        assert.deepStrictEqual(
          agent.given.slice(1).map((given) => [given.prompt, given.steered]),
          [[`The person interrupted your last turn to say:\n\n${ALSO}\n\nTake it into account, and carry on with the task.`, undefined]],
        )
        const turns = yield* turnsOf(setup.sql, threadId)
        assert.deepStrictEqual(
          turns.map((turn) => turn.said),
          [[], [[ALSO, 'delivered']]],
        )
      }),
    )
  })

  it.live('is said in the next turn though it couldn’t be put back as the agent said it couldn’t take it', () => {
    const agent = script({
      lead: [[{ say: 'Reading the code.' }, { steered: 'refuses' }, { say: 'Done reading.' }], [{ say: 'Checked the tests too.' }]],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const setup = yield* connected(agent, { steers: true })
        yield* setup.sql.unsafe(
          `CREATE TRIGGER kept BEFORE DELETE ON turn_delivery_inputs BEGIN SELECT RAISE(ABORT, 'Refused for a test'); END`,
        )
        const threadId = yield* sentNow(setup, 'claude-code', 'Reading the code.')
        yield* until(setup.client.GetThread({ threadId }), (value) => idle(value) && said(value.items).includes('Checked the tests too.'))
        assert.lengthOf(
          agent.given.filter((given) => given.prompt.includes(ALSO)),
          1,
        )
      }),
    )
  })

  it.live('stops the turn and says it in the next, on an agent that doesn’t steer, though its connection says it could', () => {
    const agent = script({ lead: [[{ say: 'Reading the code.' }, { steered: 'takes' }], [{ say: 'Checked the tests too.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        // Codex's adapter says it steers; its strategy says why Althar doesn't steer it (the registry's `steers`).
        const setup = yield* connected(agent, { steers: true })
        const threadId = yield* sentNow(setup, 'codex', 'Reading the code.')
        yield* until(setup.client.GetThread({ threadId }), (value) => idle(value) && said(value.items).includes('Checked the tests too.'))
        played(agent)
        assert.deepStrictEqual(
          agent.given.slice(1).map((given) => [given.prompt, given.steered]),
          [[`The person interrupted your last turn to say:\n\n${ALSO}\n\nTake it into account, and carry on with the task.`, undefined]],
        )
        assert.deepStrictEqual(yield* turnsOf(setup.sql, threadId), [
          { state: 'interrupted', said: [] },
          { state: 'completed', said: [[ALSO, 'delivered']] },
        ])
      }),
    )
  })
})

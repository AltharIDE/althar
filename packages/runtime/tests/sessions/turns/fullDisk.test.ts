import { randomBytes } from 'node:crypto'
import { existsSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort, type ThreadItem, type ThreadSnapshot } from '@althar/contracts'
import { played, type Script, script } from '@althar/provider-adapters/testing'
import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Context, Duration, Effect, Exit, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'

import { connection, services } from '../../../src/api/api'
import { Secrets } from '../../../src/connections/secrets'
import { Folders } from '../../../src/workspace/projects/folders'

import { fakeAgents, fakeConnectors, repository } from '../../support/support'

/*
 * A disk with no room left under the store, as a turn or an agent's start goes on: what can't be written doesn't leave the
 * conversation waiting on it for good (store/instance/reserve.ts). The disk is full here as SQLite says it is: by a trigger
 * where one write is meant, and by the size the store may be where any is.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

/**
 * The runtime on a store of its own, with a client, its agents played as `agent` scripts them. Given a prompt, the agent
 * holds until `goOn` is run, now and from then on: what fills the disk comes as the turn is under way.
 */
const connected = (agent: Script, database = join(mkdtempSync(join(tmpdir(), 'althar-full-')), 'althar.sqlite')) =>
  Effect.gen(function* () {
    let letGo = () => {}
    let asked = 0
    const held = new Promise<void>((resolve) => {
      letGo = resolve
    })
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    const context = yield* Layer.build(
      services({
        database,
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: fakeAgents({
          script: agent,
          promptAsked: () => {
            asked += 1
            return held
          },
        }),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        accountsRoot: mkdtempSync(join(tmpdir(), 'althar-accounts-')),
        artifactsRoot: mkdtempSync(join(tmpdir(), 'althar-artifacts-')),
        reserve: { every: Duration.millis(50) },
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
    const sql = Context.get(context, SqlClient.SqlClient)
    /** Leaves the store no room for these writes, until what it gives back is run. */
    const noRoomFor = (...writes: ReadonlyArray<string>) =>
      Effect.as(
        Effect.forEach(writes, (write, n) =>
          sql.unsafe(`CREATE TEMP TRIGGER full_${n} BEFORE ${write} BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END`),
        ),
        Effect.asVoid(Effect.forEach(writes, (_write, n) => sql.unsafe(`DROP TRIGGER full_${n}`))),
      )
    const newTask = Effect.gen(function* () {
      const project = yield* client.OpenProject({
        commandId: commandId(),
        grant: yield* Context.get(context, Folders).allow(repository()),
      })
      return (yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Fix the layout' })).threadId
    })
    return { client, sql, noRoomFor, newTask, database, goOn: Effect.sync(() => letGo()), asked: Effect.sync(() => asked) }
  })

const said = (thread: ThreadSnapshot) => thread.items.flatMap((item) => (item.kind === 'agent_message' ? [item.content.text] : []))
const errors = (items: ReadonlyArray<ThreadItem>) =>
  items.flatMap((item) =>
    item.kind === 'notice' && item.content.severity === 'error' ? [[item.content.title, item.content.description]] : [],
  )
/** Whether the window shows the thread as waiting on its agent: a turn under way, or an agent starting. */
const thinking = (thread: ThreadSnapshot) => thread.session?.turnRunning === true || thread.session?.state === 'starting'

const send = (setup: Effect.Success<ReturnType<typeof connected>>, threadId: string, body: string) =>
  setup.client.Send({ commandId: commandId(), threadId, body, disposition: 'after_current' })
const start = (setup: Effect.Success<ReturnType<typeof connected>>, threadId: string) =>
  setup.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })

/** A turn under way, its agent given the prompt and holding it. */
const underWay = (setup: Effect.Success<ReturnType<typeof connected>>) =>
  Effect.gen(function* () {
    const threadId = yield* setup.newTask
    yield* start(setup, threadId)
    yield* until(setup.asked, (prompts) => prompts === 1)
    return threadId
  })

describe('a disk with no room for the store', () => {
  it.live('ends a start that can’t be written as one that failed, and the next start takes the thread', () => {
    const agent = script({ lead: [[{ say: 'Here now.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const setup = yield* connected(agent)
        const threadId = yield* setup.newTask
        const room = yield* setup.noRoomFor('UPDATE ON provider_sessions')
        yield* setup.goOn
        const failed = yield* Effect.flip(start(setup, threadId))
        assert.deepInclude(failed, { code: { _tag: 'DiskFull' } })
        yield* room
        const thread = yield* until(setup.client.GetThread({ threadId }), (one) => !thinking(one) && errors(one.items).length > 0)
        assert.isNull(thread.session)
        assert.deepStrictEqual(errors(thread.items), [
          ["Fake claude-code couldn't start.", 'Althar couldn’t save what it needs to start. Free some space, then try again.'],
        ])
        yield* start(setup, threadId)
        yield* until(setup.client.GetThread({ threadId }), (one) => said(one).includes('Here now.') && !thinking(one))
        played(agent)
      }),
    )
  })

  it.live('gives what waited for a turn by itself once there is room, with nothing more said', () => {
    const agent = script({ lead: [[{ say: 'Here now.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const setup = yield* connected(agent)
        const threadId = yield* setup.newTask
        const room = yield* setup.noRoomFor('INSERT ON turn_deliveries')
        yield* setup.goOn
        yield* start(setup, threadId)
        yield* until(setup.client.GetThread({ threadId }), (one) => one.session?.held === true)
        assert.deepStrictEqual(agent.given, [])
        yield* room
        const thread = yield* until(setup.client.GetThread({ threadId }), (one) => said(one).includes('Here now.') && !thinking(one))
        assert.deepStrictEqual(errors(thread.items), [])
        played(agent)
      }),
    )
  })

  it.live('writes a turn’s end once there is room, and takes what was said meanwhile', () => {
    const agent = script({ lead: [[{ say: 'Reading.' }], [{ say: 'And after.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const setup = yield* connected(agent)
        const threadId = yield* underWay(setup)
        const room = yield* setup.noRoomFor('UPDATE ON turn_deliveries')
        yield* setup.goOn
        // Over as the window has it, though the record can't say so yet.
        yield* until(setup.client.GetThread({ threadId }), (one) => !thinking(one))
        yield* send(setup, threadId, 'Go on.')
        yield* room
        const thread = yield* until(setup.client.GetThread({ threadId }), (one) => said(one).includes('And after.') && !thinking(one))
        // Nothing of its answer was lost, so nothing says any was.
        assert.deepStrictEqual(errors(thread.items), [])
        played(agent)
      }),
    )
  })

  it.live('ends a turn whose answer it had no room for as failed, in the disk’s words, and takes the next', () => {
    const agent = script({ lead: [[{ say: 'Reading.' }, { uses: 'Read the layout' }], [{ say: 'And after.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const setup = yield* connected(agent)
        const threadId = yield* underWay(setup)
        const room = yield* setup.noRoomFor('INSERT ON change_log', 'INSERT ON thread_items')
        yield* setup.goOn
        yield* until(setup.client.GetThread({ threadId }), (one) => !thinking(one))
        yield* room
        const thread = yield* until(setup.client.GetThread({ threadId }), (one) => errors(one.items).length > 0)
        assert.deepStrictEqual(errors(thread.items), [
          ['This computer’s disk is full.', 'Althar couldn’t save all of this answer. Free some space, then try again.'],
        ])
        assert.deepStrictEqual(yield* setup.sql`SELECT state, error_class FROM turn_deliveries WHERE thread_id = ${threadId}`, [
          { state: 'failed', errorClass: 'disk_full' },
        ])
        yield* send(setup, threadId, 'Go on.')
        yield* until(setup.client.GetThread({ threadId }), (one) => said(one).includes('And after.') && !thinking(one))
        played(agent)
      }),
    )
  })

  it.live('says a full disk at once, in the room kept beside the store', () => {
    const agent = script({ lead: [[{ say: 'Reading.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const setup = yield* connected(agent)
        const kept = join(setup.database, '..', 'kept-room')
        const threadId = yield* underWay(setup)
        yield* until(
          Effect.sync(() => existsSync(kept)),
          (there) => there,
        )
        // The disk's own room is what the kept file takes: let go, there is some again.
        const full = yield* setup.noRoomFor('UPDATE ON turn_deliveries')
        yield* setup.goOn
        yield* Effect.forkScoped(
          Effect.andThen(
            until(
              Effect.sync(() => existsSync(kept)),
              (there) => !there,
            ),
            full,
          ),
        )
        yield* until(
          setup.sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`,
          ([turn]) => turn?.state === 'completed',
        )
        played(agent)
      }),
    )
  })

  it.live('goes on after any write met no room, whichever it was', () => {
    const agent = script({ lead: [[{ say: 'Reading.' }], [{ say: 'And after.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const setup = yield* connected(agent)
        const threadId = yield* underWay(setup)
        // No larger than it is, and what is free in it taken: SQLite's own full disk, met by each write that needs a page.
        const [{ pageCount } = { pageCount: 0 }] = yield* setup.sql<{ pageCount: number }>`PRAGMA page_count`
        yield* setup.sql.unsafe(`PRAGMA max_page_count = ${pageCount}`)
        yield* setup.sql`CREATE TABLE IF NOT EXISTS filler (bytes BLOB)`.pipe(Effect.ignore)
        yield* Effect.exit(Effect.forever(setup.sql`INSERT INTO filler VALUES (zeroblob(3000))`))
        yield* setup.goOn
        yield* until(setup.client.GetThread({ threadId }), (one) => !thinking(one))
        yield* setup.sql.unsafe('PRAGMA max_page_count = 1000000')
        yield* send(setup, threadId, 'Go on.')
        yield* until(setup.client.GetThread({ threadId }), (one) => said(one).includes('And after.') && !thinking(one))
        played(agent)
      }),
    )
  })

  it.live('leaves nothing thinking once Althar is opened again', () => {
    const agent = script({ lead: [[{ say: 'Reading.' }]] })
    return Effect.gen(function* () {
      let quit = 0
      const { threadId, database } = yield* Effect.scoped(
        Effect.gen(function* () {
          const setup = yield* connected(agent)
          const threadId = yield* underWay(setup)
          yield* setup.noRoomFor('UPDATE ON turn_deliveries', 'UPDATE ON provider_sessions')
          yield* setup.goOn
          yield* until(setup.client.GetThread({ threadId }), (one) => !thinking(one))
          quit = performance.now()
          return { threadId, database: setup.database }
        }),
      )
      // Quitting waits for no room.
      assert.isBelow(performance.now() - quit, 5_000)
      const again = script({ lead: [[{ say: 'And after.' }]] })
      yield* Effect.scoped(
        Effect.gen(function* () {
          const setup = yield* connected(again, database)
          yield* setup.goOn
          assert.isFalse(thinking(yield* setup.client.GetThread({ threadId })))
          assert.isTrue(Exit.isSuccess(yield* Effect.exit(start(setup, threadId))))
          yield* until(setup.client.GetThread({ threadId }), (one) => said(one).includes('And after.') && !thinking(one))
        }),
      )
    })
  })
})

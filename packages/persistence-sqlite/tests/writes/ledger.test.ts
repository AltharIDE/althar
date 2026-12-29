import { AggregateType, Ids, newId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Context, Deferred, Effect, Exit, Fiber, Layer, Queue } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { TASK_OF, THREAD_OF, taskOfChange, threadOfChange } from '../../src/writes/changeOf'
import { ChangeCause, Ledger } from '../../src/writes/ledger'
import { seed, seedRun } from '../fixtures'
import { InMemory, WebCrypto } from '../support'

const Env = Ledger.layer.pipe(Layer.provideMerge(Layer.mergeAll(InMemory, WebCrypto)))

describe('Ledger', () => {
  it.effect('tells clients about a change without recording a fact', () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const sql = yield* SqlClient.SqlClient
      const { projectId } = yield* seed
      yield* ledger.notify({ projectId, aggregateType: 'thread_item', aggregateId: 'item_1', aggregateRevision: 2 })
      const [change] = yield* ledger.changesSince(0, 10)
      assert.deepStrictEqual(
        { type: change?.aggregateType, id: change?.aggregateId, revision: change?.aggregateRevision },
        { type: 'thread_item', id: 'item_1', revision: 2 },
      )
      const [events] = yield* sql<{ count: number }>`SELECT count(*) AS count FROM record_events`
      assert.strictEqual(events?.count, 0)
    }).pipe(Effect.provide(Env)),
  )

  it.effect('keeps who made each change and the command that caused it beside it, and nothing for Althar’s own', () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const sql = yield* SqlClient.SqlClient
      const { actorId, projectId } = yield* seed
      const commandId = `cmd_${'1'.repeat(32)}`
      // Althar's own work, as an agent's message streams: nobody, and no row.
      const streamed = yield* ledger.notify({ projectId, aggregateType: 'thread_item', aggregateId: 'item_1', aggregateRevision: 1 })
      // A change made while a command is answered names it, and who sent it.
      const answered = yield* ledger
        .notify({ projectId, aggregateType: 'thread_item', aggregateId: 'item_1', aggregateRevision: 2 })
        .pipe(Effect.provideService(ChangeCause, { actorId, commandId }))
      // A fact names its own actor and command; one with none takes the command answered, by the same actor.
      yield* ledger
        .record({
          projectId,
          aggregateType: 'project',
          aggregateId: projectId,
          aggregateRevision: 1,
          type: 'project.renamed',
          payload: {},
          actorId,
        })
        .pipe(Effect.provideService(ChangeCause, { actorId, commandId }))
      // And a fact with no command, out of any, its actor alone.
      yield* ledger.record({
        projectId,
        aggregateType: 'project',
        aggregateId: projectId,
        aggregateRevision: 2,
        type: 'project.renamed',
        payload: {},
        actorId,
      })
      // Once the command has answered, what a fiber it started writes is that work's own: nobody, and a fact its actor.
      const closed = { actorId, commandId, open: false }
      const after = yield* ledger
        .notify({ projectId, aggregateType: 'thread_item', aggregateId: 'item_2', aggregateRevision: 1 })
        .pipe(Effect.provideService(ChangeCause, closed))
      yield* ledger
        .record({
          projectId,
          aggregateType: 'project',
          aggregateId: projectId,
          aggregateRevision: 3,
          type: 'project.renamed',
          payload: {},
          actorId,
        })
        .pipe(Effect.provideService(ChangeCause, closed))
      const causes = yield* sql<{ cursor: number; actorId: string; commandId: string | null }>`
        SELECT cursor, actor_id, command_id FROM change_log_causes ORDER BY cursor`
      assert.isTrue(streamed > 0 && answered === streamed + 1 && after === answered + 3)
      assert.deepStrictEqual(causes, [
        { cursor: answered, actorId, commandId },
        { cursor: answered + 1, actorId, commandId },
        { cursor: answered + 2, actorId, commandId: null },
        { cursor: after + 1, actorId, commandId: null },
      ])
    }).pipe(Effect.provide(Env)),
  )

  it.effect('writes a change with its cause or not at all, so a watch never reads it without who made it', () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const { projectId } = yield* seed
      // A cause the table refuses: the change it came with goes with it.
      const refused = yield* Effect.exit(
        ledger
          .notify({ projectId, aggregateType: 'thread_item', aggregateId: 'item_1', aggregateRevision: 1 })
          .pipe(Effect.provideService(ChangeCause, { actorId: 'act_not_one', commandId: `cmd_${'1'.repeat(32)}` })),
      )
      assert.isTrue(Exit.isFailure(refused))
      assert.deepStrictEqual(yield* ledger.changesSince(0, 10), [])
    }).pipe(Effect.provide(Env)),
  )

  it.effect('makes each change’s checkpoint as it writes the change, leaving the trigger nothing to do', () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const sql = yield* SqlClient.SqlClient
      const { actorId, projectId } = yield* seed
      // Without the trigger, a change that came with none would keep none.
      yield* sql`DROP TRIGGER change_log_checkpoint`
      yield* ledger.notify({ projectId, aggregateType: 'thread_item', aggregateId: 'item_1', aggregateRevision: 1 })
      yield* ledger.record({
        aggregateType: 'project',
        aggregateId: projectId,
        aggregateRevision: 1,
        type: 'project.renamed',
        payload: {},
        actorId,
      })
      const checkpoints = yield* sql<{ checkpoint: string | null }>`SELECT checkpoint FROM change_log ORDER BY cursor`
      assert.lengthOf(checkpoints, 2)
      for (const { checkpoint } of checkpoints) assert.match(checkpoint ?? '', /^[0-9a-f]{32}$/)
      assert.notStrictEqual(checkpoints[0]?.checkpoint, checkpoints[1]?.checkpoint)
    }).pipe(Effect.provide(Env)),
  )

  it.live('wakes a listener when the feed grows, and only then', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const ledger = yield* Ledger
        const { actorId, projectId } = yield* seed
        const feed = yield* ledger.listen
        const grown = Queue.take(feed)
        // Nothing yet: the wait doesn't return.
        assert.isTrue(Exit.isFailure(yield* Effect.exit(Effect.timeout(grown, '10 millis'))))
        yield* ledger.notify({ projectId, aggregateType: 'thread_item', aggregateId: 'item_1', aggregateRevision: 1 })
        // The wake waits in the listener's queue from the step that commits it, before anything else runs.
        assert.strictEqual(Queue.sizeUnsafe(feed), 1)
        yield* grown
        yield* ledger.record({
          aggregateType: 'project',
          aggregateId: projectId,
          aggregateRevision: 1,
          type: 'project.renamed',
          payload: {},
          actorId,
        })
        yield* ledger.notify({ projectId, aggregateType: 'thread_item', aggregateId: 'item_1', aggregateRevision: 2 })
        // Several changes since it last looked wake it once, not once each.
        yield* grown
        assert.isTrue(Exit.isFailure(yield* Effect.exit(Effect.timeout(grown, '10 millis'))))
      }),
    ).pipe(Effect.provide(Env)),
  )

  it.live('wakes a listener once what grew the feed is committed, and never for what was rolled back', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const ledger = yield* Ledger
        const sql = yield* SqlClient.SqlClient
        const { projectId } = yield* seed
        const grown = Queue.take(yield* ledger.listen)
        const asleep = Effect.map(Effect.exit(Effect.timeout(grown, '10 millis')), Exit.isFailure)
        yield* sql.withTransaction(
          Effect.gen(function* () {
            yield* ledger.notify({ projectId, aggregateType: 'thread_item', aggregateId: 'item_1', aggregateRevision: 1 })
            // Grown, not committed: a reader on another connection couldn't read it yet, so nobody is told.
            assert.isTrue(yield* asleep)
          }),
        )
        yield* grown
        const undone = sql.withTransaction(
          Effect.andThen(
            ledger.notify({ projectId, aggregateType: 'thread_item', aggregateId: 'item_1', aggregateRevision: 2 }),
            Effect.fail('undone'),
          ),
        )
        assert.strictEqual(yield* Effect.flip(undone), 'undone')
        assert.isTrue(yield* asleep)
      }),
    ).pipe(Effect.provide(Env)),
  )

  it.live('wakes a listener at once for what a fiber left going by a transaction adds outside it after it ended', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const ledger = yield* Ledger
        const sql = yield* SqlClient.SqlClient
        const { projectId } = yield* seed
        const grown = Queue.take(yield* ledger.listen)
        const ended = yield* Deferred.make<void>()
        const change = ledger.notify({ projectId, aggregateType: 'thread_item', aggregateId: 'item_1', aggregateRevision: 1 })
        const outside = (context: Context.Context<never>) => Context.omit(sql.transactionService)(context)
        // Forked inside a transaction, it adds to the feed once the transaction is over. In the transaction it can't, as
        // a statement in one that ended fails; outside it, nothing is left to wait for.
        const late = yield* sql.withTransaction(
          Effect.forkChild(Effect.andThen(Deferred.await(ended), Effect.zip(Effect.flip(change), Effect.updateContext(change, outside)))),
        )
        yield* Deferred.succeed(ended, undefined)
        const [refused] = yield* Fiber.join(late)
        assert.strictEqual(refused._tag, 'SqlError')
        yield* grown
        assert.lengthOf(yield* ledger.changesSince(0, 10), 1)
      }),
    ).pipe(Effect.provide(Env)),
  )

  it.effect('records a fact and tells clients the aggregate changed', () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const sql = yield* SqlClient.SqlClient
      const { actorId, projectId } = yield* seed
      yield* TestClock.adjust(5)
      const event = yield* ledger.record({
        projectId,
        aggregateType: 'project',
        aggregateId: projectId,
        aggregateRevision: 1,
        type: 'project.created',
        payload: { name: 'Meridian' },
        actorId,
      })
      assert.match(event.id, /^evt_[0-9a-f]{32}$/)
      assert.strictEqual(event.occurredAt, '1970-01-01T00:00:00.005Z')
      const [stored] = yield* sql<{ payload: string; commandId: string | null }>`SELECT payload, command_id FROM record_events`
      assert.deepStrictEqual(JSON.parse(stored?.payload ?? ''), { name: 'Meridian' })
      assert.isNull(stored?.commandId)
      const changes = yield* ledger.changesSince(0, 10)
      assert.deepStrictEqual(
        changes.map((change) => [change.projectId, change.aggregateType, change.aggregateId, change.aggregateRevision]),
        [[projectId, 'project', projectId, 1]],
      )
    }).pipe(Effect.provide(Env)),
  )

  it.effect('feeds changes in order, from any cursor, a page at a time', () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const { actorId, projectId } = yield* seed
      for (const revision of [1, 2, 3, 4, 5]) {
        yield* ledger.record({
          aggregateType: 'project',
          aggregateId: projectId,
          aggregateRevision: revision,
          type: 'project.renamed',
          payload: {},
          actorId,
        })
      }
      const firstPage = yield* ledger.changesSince(0, 2)
      assert.deepStrictEqual(
        firstPage.map((change) => change.aggregateRevision),
        [1, 2],
      )
      const rest = yield* ledger.changesSince(firstPage.at(-1)?.cursor ?? 0, 10)
      assert.deepStrictEqual(
        rest.map((change) => change.aggregateRevision),
        [3, 4, 5],
      )
      assert.isTrue(rest.every((change, index) => index === 0 || change.cursor > (rest[index - 1]?.cursor ?? 0)))
      assert.lengthOf(yield* ledger.changesSince(rest.at(-1)?.cursor ?? 0, 10), 0)
      assert.lengthOf(yield* ledger.changesSince(0, 0), 1)
    }).pipe(Effect.provide(Env)),
  )

  it.effect('puts each change in its log, the one after its last, written at once or rolled back with what it came with', () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const sql = yield* SqlClient.SqlClient
      const { actorId, projectId } = yield* seed
      const other = yield* newId(Ids.project)
      yield* sql`INSERT INTO projects ${sql.insert({ id: other, name: 'Harbor', slug: 'harbor', createdByActorId: actorId, createdAt: '2026-12-09T01:00:00.000Z' })}`
      // Changes of two projects and of none, at once from many fibers; every fifth in a transaction that fails.
      const logs = [projectId, other, undefined] as const
      yield* Effect.forEach(
        Array.from({ length: 60 }, (_, n) => n),
        (n) => {
          const write: Effect.Effect<unknown, unknown> =
            n % 2 === 0
              ? ledger.notify({ projectId: logs[n % 3], aggregateType: 'thread_item', aggregateId: `item_${n}`, aggregateRevision: 1 })
              : ledger.record({
                  projectId: logs[n % 3],
                  aggregateType: logs[n % 3] === undefined ? 'connection' : 'task',
                  aggregateId: `of_${n}`,
                  aggregateRevision: 1,
                  type: 'task.made',
                  payload: {},
                  actorId,
                })
          return n % 5 === 4 ? Effect.ignore(sql.withTransaction(Effect.andThen(write, Effect.fail('failed')))) : write
        },
        { concurrency: 'unbounded', discard: true },
      )
      // A project's own change is on its log alone: the workspace's is read by whoever sees the workspace, a project's by whoever sees it.
      yield* ledger.notify({ projectId: other, aggregateType: 'project', aggregateId: other, aggregateRevision: 2 })
      const places = yield* sql<{ log: string; sequence: number; cursor: number; projectId: string | null }>`
        SELECT p.log, p.sequence, p.cursor, c.project_id FROM change_log_places p JOIN change_log c ON c.cursor = p.cursor ORDER BY p.log, p.sequence`
      const kept = yield* sql<{ cursor: number }>`SELECT cursor FROM change_log ORDER BY cursor`
      // 48 kept, 16 of each, and the project's own change: each in one place.
      assert.lengthOf(kept, 49)
      assert.lengthOf(places, 49)
      for (const log of [projectId, other, '']) {
        const of = places.filter((place) => place.log === log)
        // Gapless from 1, in the order of the cursor.
        assert.deepStrictEqual(
          of.map((place) => place.sequence),
          of.map((_, n) => n + 1),
        )
        assert.deepStrictEqual(
          of.map((place) => place.cursor),
          of.map((place) => place.cursor).toSorted((a, b) => a - b),
        )
        assert.isTrue(of.every((place) => (place.projectId ?? '') === log))
      }
      assert.deepStrictEqual(
        places.filter((place) => place.cursor === kept.at(-1)?.cursor).map((place) => [place.log, place.sequence]),
        [[other, 17]],
      )
    }).pipe(Effect.provide(Env)),
  )

  it.effect('refuses a malformed fact', () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const { actorId, projectId } = yield* seed
      const exit = yield* Effect.exit(
        ledger.record({ aggregateType: 'project', aggregateId: projectId, aggregateRevision: 0, type: 'Created', payload: {}, actorId }),
      )
      assert.isTrue(Exit.isFailure(exit))
      assert.lengthOf(yield* ledger.changesSince(0, 10), 0)
    }).pipe(Effect.provide(Env)),
  )

  it.effect("commits with the caller's write, or not at all", () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const sql = yield* SqlClient.SqlClient
      const { actorId, projectId } = yield* seed
      const renameThenFail = Effect.gen(function* () {
        yield* sql`UPDATE projects SET name = 'Renamed' WHERE id = ${projectId}`
        yield* ledger.record({
          aggregateType: 'project',
          aggregateId: projectId,
          aggregateRevision: 2,
          type: 'project.renamed',
          payload: {},
          actorId,
        })
        return yield* Effect.fail('the command failed after recording')
      }).pipe(sql.withTransaction)
      assert.isTrue(Exit.isFailure(yield* Effect.exit(renameThenFail)))
      const [project] = yield* sql<{ name: string }>`SELECT name FROM projects WHERE id = ${projectId}`
      assert.strictEqual(project?.name, 'Meridian')
      assert.lengthOf(yield* sql`SELECT 1 FROM record_events`, 0)
      assert.lengthOf(yield* ledger.changesSince(0, 10), 0)
    }).pipe(Effect.provide(Env)),
  )

  it.effect('stores an empty payload when a fact has none', () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const sql = yield* SqlClient.SqlClient
      const { actorId, projectId } = yield* seed
      yield* ledger.record({
        aggregateType: 'project',
        aggregateId: projectId,
        aggregateRevision: 1,
        type: 'project.opened',
        payload: undefined,
        actorId,
      })
      const [stored] = yield* sql<{ payload: string }>`SELECT payload FROM record_events`
      assert.strictEqual(stored?.payload, '{}')
    }).pipe(Effect.provide(Env)),
  )

  it.effect('keeps the task and thread each change is of as it adds it, and none for what is no task’s or of no project', () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const sql = yield* SqlClient.SqlClient
      const { actorId, projectId, taskId, threadId, runId } = yield* seedRun
      const coordinator = yield* newId(Ids.thread)
      yield* sql`INSERT INTO threads ${sql.insert({ id: coordinator, projectId, kind: 'coordinator', ownerActorId: actorId, createdAt: '2026-12-01T10:00:00.000Z' })}`
      const item = (thread: string, sequence: number, kind: string, subjectId: string | null) =>
        Effect.gen(function* () {
          const id = yield* newId(Ids.threadItem)
          yield* sql`INSERT INTO thread_items ${sql.insert({ id, projectId, threadId: thread, sequence, kind, content: '{}', subjectId, createdAt: '2026-12-01T10:00:00.000Z' })}`
          return id
        })
      const said = yield* item(threadId, 1, 'agent_message', null)
      const card = yield* item(coordinator, 1, 'task', taskId)
      const changes = [
        ['thread_item', said],
        // A task's card in its coordinator's thread is of the task, in the coordinator's thread.
        ['thread_item', card],
        ['task', taskId],
        ['run', runId],
        ['project', projectId],
      ] as const
      for (const [aggregateType, aggregateId] of changes)
        yield* ledger.notify({ projectId, aggregateType, aggregateId, aggregateRevision: 1 })
      // A change of no project is of no task, whatever it names.
      yield* ledger.notify({ aggregateType: 'task', aggregateId: taskId, aggregateRevision: 2 })
      const written = yield* sql<{
        taskId: string | null
        threadId: string | null
      }>`SELECT o.task_id, o.thread_id FROM change_log c JOIN change_log_of o ON o.cursor = c.cursor ORDER BY c.cursor`
      assert.deepStrictEqual(written, [
        { taskId, threadId },
        { taskId, threadId: coordinator },
        { taskId, threadId },
        { taskId, threadId },
        { taskId: null, threadId: null },
        { taskId: null, threadId },
      ])
    }).pipe(Effect.provide(Env)),
  )

  it.effect('fills the task and thread of the feed’s history a batch at a time, newest first, reading it the same throughout', () =>
    Effect.gen(function* () {
      const ledger = yield* Ledger
      const sql = yield* SqlClient.SqlClient
      const { projectId, taskId, threadId, runId, nodeId } = yield* seedRun
      for (const [aggregateType, aggregateId] of [
        ['task', taskId],
        ['thread', threadId],
        ['node', nodeId],
        ['run', runId],
        ['project', projectId],
      ] as const)
        yield* ledger.notify({ projectId, aggregateType, aggregateId, aggregateRevision: 1 })
      // As 0112 leaves a store's history: the changes it had with nothing kept of them, and where the ledger's keeping began.
      yield* sql`DELETE FROM change_log_of`
      yield* sql`INSERT INTO change_log_history (unfilled_before) SELECT max(cursor) + 1 FROM change_log`
      const read = sql<{ taskId: string | null; threadId: string | null }>`
        SELECT ${sql.unsafe(taskOfChange)} AS task_id, ${sql.unsafe(threadOfChange)} AS thread_id FROM change_log c ORDER BY c.cursor`
      const filled = sql<{
        filled: number
      }>`SELECT c.cursor IN (SELECT cursor FROM change_log_of) AS filled FROM change_log c ORDER BY c.cursor`
      const expected = [
        { taskId, threadId },
        { taskId, threadId },
        // A node's thread isn't read again for it, but its task's card is.
        { taskId, threadId: null },
        { taskId, threadId },
        { taskId: null, threadId: null },
      ]
      assert.deepStrictEqual(yield* read, expected)
      // A change the ledger adds after it is written as it is added.
      yield* ledger.notify({ projectId, aggregateType: 'task', aggregateId: taskId, aggregateRevision: 2 })
      assert.deepStrictEqual(yield* read, [...expected, { taskId, threadId }])
      assert.isTrue(yield* ledger.fillHistory(2))
      assert.deepStrictEqual(
        (yield* filled).map((row) => row.filled),
        [0, 0, 0, 1, 1, 1],
      )
      assert.deepStrictEqual(yield* read, [...expected, { taskId, threadId }])
      assert.isTrue(yield* ledger.fillHistory(2))
      assert.isFalse(yield* ledger.fillHistory(2))
      assert.deepStrictEqual(
        (yield* filled).map((row) => row.filled),
        [1, 1, 1, 1, 1, 1],
      )
      assert.deepStrictEqual(yield* sql`SELECT * FROM change_log_history`, [])
      assert.deepStrictEqual(yield* read, [...expected, { taskId, threadId }])
      // Nothing left, nothing to do.
      assert.isFalse(yield* ledger.fillHistory(2))
      // A change a reader meets before what it is of is kept is worked out as it is read.
      yield* sql`INSERT INTO change_log ${sql.insert({ projectId, aggregateType: 'run', aggregateId: runId, aggregateRevision: 2, changedAt: '2026-12-01T10:00:00.000Z' })}`
      assert.deepStrictEqual((yield* read).at(-1), { taskId, threadId })
    }).pipe(Effect.provide(Env)),
  )

  it('says the task and thread of every kind of change the feed names', () => {
    // A kind added to the feed says the task and thread it is of, or that it is none's: the records are typed so, and
    // this reads them.
    assert.deepStrictEqual(Object.keys(TASK_OF).toSorted(), [...AggregateType.literals].toSorted())
    assert.deepStrictEqual(Object.keys(THREAD_OF).toSorted(), [...AggregateType.literals].toSorted())
  })
})

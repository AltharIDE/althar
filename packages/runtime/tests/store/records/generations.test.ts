import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { Database, Ledger } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Background, backgroundLayer } from '../../../src/kit/background/background'
import { RuntimeConfig, WebCrypto } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import {
  nextRunGeneration,
  nextSessionGeneration,
  refusalsLayer,
  runRefuses,
  sessionRefuses,
  STALE_WRITE,
  WORKSPACE,
} from '../../../src/store/records/generations'
import { admitAttempt, moveAttempt, moveAttemptFrom, StaleGeneration } from '../../../src/store/records/nodeAttempts'

/*
 * Whoever controls a run attempt holds it under a generation the store raises each time it is taken over
 * (store/records/generations.ts; docs/architecture/02, "Controller generation and fencing"). A node attempt's move says
 * the generation it is made under, and one older than its run's is refused where every move is made, changing nothing,
 * and kept as an observation.
 */

const hex = (n: number) => n.toString(16).padStart(32, '0')
const PROJECT = `proj_${hex(1)}` as ProjectId
const RUN = `run_${hex(1)}`
const AT = '2026-11-30T09:00:00.000Z'

const config = Layer.succeed(RuntimeConfig, { worktreeRoot: tmpdir(), appVersion: 'test', deviceName: 'Host' })

/** A launch of the runtime as far as generations need: the store, this launch, which reconciles the last, and where refusals are kept. */
const launch = (filename = ':memory:') =>
  Instance.layer.pipe(
    Layer.provideMerge(Ledger.layer),
    Layer.provideMerge(Database.layer({ filename })),
    Layer.provideMerge(WebCrypto),
    Layer.provideMerge(config),
    Layer.provideMerge(backgroundLayer),
    Layer.provideMerge(refusalsLayer),
  )

const profile = () => join(mkdtempSync(join(tmpdir(), 'althar-generations-')), 'profile.sqlite')

/** An attempt at the run, active under `generation`, this launch's; without its run or project, which the fence doesn't read. */
const runAttempt = (n: number, generation: number, state = 'active') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    yield* sql`PRAGMA foreign_keys = OFF`
    const id = `ratt_${hex(n)}`
    yield* sql`INSERT INTO run_attempts ${sql.insert({
      id,
      projectId: PROJECT,
      runId: RUN,
      attemptNumber: n,
      deviceId: instance.deviceId,
      controllerGeneration: generation,
      controllerInstanceId: instance.id,
      state,
      startedAt: AT,
    })}`
    return id
  })

/** A node attempt the run attempt admits, under `generation`. */
const admitted = (n: number, runAttemptId: string, generation: number) =>
  Effect.gen(function* () {
    const id = `natt_${hex(n)}`
    yield* admitAttempt({
      id,
      projectId: PROJECT,
      nodeId: `node_${hex(n)}`,
      attemptNumber: 1,
      runAttemptId,
      generation,
      input: '{}',
      admittedAt: AT,
    })
    return id
  })

const row = (id: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [found] = yield* sql<{ state: string; controllerGeneration: number; revision: number }>`
      SELECT state, controller_generation, revision FROM node_attempts WHERE id = ${id}`
    return found
  })

/** The writes refused for their generation that were kept, once the loop that keeps them has. */
const kept = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  yield* Effect.flatMap(Background, (background) => background.settled)
  const rows = yield* sql<{ subjectType: string; subjectId: string; projectId: string | null; payload: string; source: string }>`
    SELECT subject_type, subject_id, project_id, payload, source FROM observations WHERE kind = ${STALE_WRITE} ORDER BY rowid`
  // Each has an id of its own, made of what it says: left out of what is compared.
  return rows.map((one) => {
    const { id, ...payload } = JSON.parse(one.payload) as Record<string, unknown>
    assert.match(String(id), /^[0-9a-f]{32}$/)
    return { ...one, payload }
  })
})

const generationOf = (runAttemptId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [found] = yield* sql<{ controllerGeneration: number; controllerInstanceId: string; state: string }>`
      SELECT controller_generation, controller_instance_id, state FROM run_attempts WHERE id = ${runAttemptId}`
    return found
  })

describe('a controller generation', () => {
  it.effect('lets a move under its run’s generation through, and leaves that generation on the attempt', () =>
    Effect.gen(function* () {
      const id = yield* admitted(1, yield* runAttempt(1, 3), 3)
      assert.strictEqual(yield* moveAttempt(id, { to: 'running', by: 'Runs.started', under: 3 }), 2)
      assert.deepStrictEqual(yield* row(id), { state: 'running', controllerGeneration: 3, revision: 2 })
      assert.deepStrictEqual(yield* kept, [])
    }).pipe(Effect.provide(launch())),
  )

  it.effect('refuses a move from an older generation, changing nothing, and keeps it as an observation', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const own = yield* runAttempt(1, 1)
      const id = yield* admitted(1, own, 1)
      // Taken over: whoever read the run at its first generation still holds 1.
      yield* sql`UPDATE run_attempts SET controller_generation = 2 WHERE id = ${own}`
      const refused = yield* Effect.flip(
        // In a transaction, as a controller's writes are: what it wrote beside the move goes with it, the observation stays.
        sql.withTransaction(
          Effect.gen(function* () {
            yield* sql`UPDATE node_attempts SET output = '{"stale":true}' WHERE id = ${id}`
            return yield* moveAttempt(id, { to: 'succeeded', set: { endedAt: AT }, by: 'Runs.ended', under: 1 })
          }),
        ),
      )
      assert.instanceOf(refused, StaleGeneration)
      assert.deepStrictEqual([refused.generation, refused.current], [1, 2])
      assert.deepStrictEqual(yield* row(id), { state: 'admitted', controllerGeneration: 1, revision: 1 })
      assert.isNull((yield* sql<{ output: string | null }>`SELECT output FROM node_attempts WHERE id = ${id}`)[0]?.output)
      assert.deepStrictEqual(yield* kept, [
        {
          subjectType: 'node_attempt',
          subjectId: id,
          projectId: PROJECT,
          source: 'althar',
          payload: { to: 'succeeded', by: 'Runs.ended', generation: 1, current: 2, set: { endedAt: AT } },
        },
      ])
      // One that names where it moves from is refused the same way.
      const from = yield* Effect.flip(moveAttemptFrom(id, { from: 'admitted', to: 'failed', by: 'runRecovery.carryOn', under: 1 }))
      assert.instanceOf(from, StaleGeneration)
      assert.lengthOf(yield* kept, 2)
      // Whoever took it over moves it, and the workspace's own word is no controller's to be older than.
      assert.strictEqual(yield* moveAttempt(id, { to: 'running', by: 'Runs.started', under: 2 }), 2)
      assert.strictEqual(yield* moveAttempt(id, { to: 'cancelled', set: { endedAt: AT }, by: 'Tasks.suspend', under: WORKSPACE }), 3)
      assert.deepStrictEqual(yield* row(id), { state: 'cancelled', controllerGeneration: 2, revision: 3 })
      assert.lengthOf(yield* kept, 2)
    }).pipe(Effect.provide(launch())),
  )

  it.effect('is the run’s, not one attempt’s: resuming makes an attempt a generation up, and what read the one before is refused', () =>
    Effect.gen(function* () {
      const first = yield* runAttempt(1, 1, 'interrupted')
      const id = yield* admitted(1, first, 1)
      assert.strictEqual(yield* nextRunGeneration(RUN), 2)
      yield* runAttempt(2, yield* nextRunGeneration(RUN))
      // The step is carried on as the same node attempt, which the first run attempt admitted: its run's generation is what counts.
      assert.instanceOf(yield* Effect.flip(moveAttempt(id, { to: 'running', by: 'Runs.started', under: 1 })), StaleGeneration)
      assert.strictEqual(yield* moveAttempt(id, { to: 'running', by: 'Runs.started', under: 2 }), 2)
      assert.strictEqual(yield* nextRunGeneration(RUN), 3)
      assert.strictEqual(yield* nextRunGeneration(`run_${hex(9)}`), 1)
    }).pipe(Effect.provide(launch())),
  )

  it.effect('starts at the first for a thread’s first session, and a generation up for each that takes the thread over', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql`PRAGMA foreign_keys = OFF`
      const thread = `thr_${hex(1)}`
      assert.strictEqual(yield* nextSessionGeneration(thread), 1)
      yield* sql`INSERT INTO provider_sessions ${sql.insert({
        id: `sess_${hex(1)}`,
        projectId: PROJECT,
        threadId: thread,
        agentId: 'codex',
        controllerGeneration: 1,
        state: 'lost',
        startedAt: AT,
      })}`
      assert.strictEqual(yield* nextSessionGeneration(thread), 2)
      assert.strictEqual(yield* nextSessionGeneration(`thr_${hex(2)}`), 1)
    }).pipe(Effect.provide(launch())),
  )

  it.effect('refuses what an older controller would write to its run beside a step, and leaves a run that only stopped alone', () =>
    Effect.gen(function* () {
      const first = yield* runAttempt(1, 1, 'interrupted')
      const run = { runId: RUN, runAttemptId: first, generation: 1, projectId: PROJECT }
      // Stopped, and not resumed: nobody took it over, so nothing is an older controller's.
      assert.isFalse(yield* runRefuses(run, { by: 'RunShipping.acceptShipWork' }))
      assert.deepStrictEqual(yield* kept, [])
      const second = yield* runAttempt(2, yield* nextRunGeneration(RUN))
      assert.isTrue(yield* runRefuses(run, { by: 'RunShipping.acceptShipWork', heads: { one: 'abc' } }))
      assert.isFalse(yield* runRefuses({ ...run, runAttemptId: second, generation: 2 }, { by: 'RunShipping.acceptShipWork' }))
      // Asked again the same, it is the same refusal: kept once.
      assert.isTrue(yield* runRefuses(run, { by: 'RunShipping.acceptShipWork', heads: { one: 'abc' } }))
      assert.deepStrictEqual(yield* kept, [
        {
          subjectType: 'run_attempt',
          subjectId: first,
          projectId: PROJECT,
          source: 'althar',
          payload: { by: 'RunShipping.acceptShipWork', heads: { one: 'abc' }, generation: 1, current: 2 },
        },
      ])
    }).pipe(Effect.provide(launch())),
  )

  it.effect('refuses what a session writes once another took its thread over, and leaves one the store holds no generation for', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql`PRAGMA foreign_keys = OFF`
      const thread = `thr_${hex(1)}`
      const session = (n: number, generation: number | null, connected = true) =>
        Effect.as(
          sql`INSERT INTO provider_sessions ${sql.insert({
            id: `sess_${hex(n)}`,
            projectId: PROJECT,
            threadId: thread,
            agentId: 'codex',
            controllerGeneration: generation,
            // What a session has once it connected to its agent, which is when it takes the thread.
            externalSessionId: connected ? `external-${n}` : null,
            // Ended, as a thread has one live session at a time: what took it over is what counts.
            state: connected ? 'lost' : 'failed',
            startedAt: AT,
          })}`,
          `sess_${hex(n)}`,
        )
      const first = yield* session(1, 1)
      const made = yield* session(3, null)
      assert.isFalse(yield* sessionRefuses(first, { by: 'runTools.finishStep' }))
      // A replacement whose start failed never took the thread, though its row is a generation up: the lead it was to
      // replace has the thread back, and its report is its own.
      const failed = yield* session(4, yield* nextSessionGeneration(thread), false)
      assert.isFalse(yield* sessionRefuses(first, { by: 'runTools.finishStep' }))
      assert.isFalse(yield* sessionRefuses(failed, { by: 'runTools.finishStep' }))
      const second = yield* session(2, yield* nextSessionGeneration(thread))
      assert.isTrue(yield* sessionRefuses(first, { by: 'runTools.finishStep', step: 'implement' }))
      assert.isFalse(yield* sessionRefuses(second, { by: 'runTools.finishStep' }))
      assert.isFalse(yield* sessionRefuses(made, { by: 'runTools.finishStep' }))
      assert.isFalse(yield* sessionRefuses(`sess_${hex(9)}`, { by: 'runTools.finishStep' }))
      assert.deepStrictEqual(yield* kept, [
        {
          subjectType: 'provider_session',
          subjectId: first,
          projectId: PROJECT,
          source: 'althar',
          payload: { by: 'runTools.finishStep', step: 'implement', generation: 1, current: 3 },
        },
      ])
    }).pipe(Effect.provide(launch())),
  )

  it.live('keeps a refusal on disk before it is said, and there until the store has it, across a crash and a write the store refuses', () =>
    Effect.gen(function* () {
      const file = profile()
      const journal = `${file}.refused-writes.jsonl`
      const project = Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* sql`INSERT INTO projects ${sql.insert({
          id: PROJECT,
          name: 'Checkout',
          slug: 'checkout',
          createdByActorId: (yield* Instance).personId,
          createdAt: AT,
        })}`
      })
      const line = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* project
        const first = yield* runAttempt(1, 1, 'interrupted')
        yield* runAttempt(2, 2)
        // Refused inside a transaction that is then taken back, which still holds the store's writer: it is on disk already.
        let onDisk = ''
        yield* sql
          .withTransaction(
            Effect.gen(function* () {
              yield* runRefuses({ runId: RUN, runAttemptId: first, generation: 1, projectId: PROJECT }, { by: 'Runs.keeps' })
              onDisk = readFileSync(journal, 'utf8')
              return yield* Effect.fail('taken back')
            }),
          )
          .pipe(Effect.flip)
        assert.strictEqual((JSON.parse(onDisk) as { subjectId: string }).subjectId, first)
        // Once its transaction is over the store has it, and the journal is empty again.
        assert.lengthOf(yield* kept, 1)
        assert.strictEqual(readFileSync(journal, 'utf8'), '')
        return onDisk
      }).pipe(Effect.provide(launch(file)))
      // A launch that died between the two: what it kept is on disk, with a line the crash cut short, and not in the store.
      const again = (by: string, id: string, projectId: string = PROJECT) =>
        JSON.stringify({ ...(JSON.parse(line) as object), projectId, payload: { by, generation: 1, current: 2, id: id.repeat(32) } })
      // And one the store won't take yet, its project not there: it is not to be lost for that.
      const other = `proj_${hex(9)}`
      const unkept = again('Runs.ended', 'e', other)
      writeFileSync(journal, `${line}${again('Runs.started', 'f')}\n${unkept}\n{"projectId":`)
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const found = yield* kept
        // The one the store had already is there once; the one it hadn't, now.
        assert.deepStrictEqual(
          found.map((one) => one.payload.by),
          ['Runs.keeps', 'Runs.started'],
        )
        // Only what the store has left the journal: the one it refused waits there, whole.
        assert.strictEqual(readFileSync(journal, 'utf8'), `${unkept}\n`)
        yield* sql`INSERT INTO projects ${sql.insert({
          id: other,
          name: 'Other',
          slug: 'other',
          createdByActorId: (yield* Instance).personId,
          createdAt: AT,
        })}`
      }).pipe(Effect.provide(launch(file)))
      // Tried again at the next launch, the store takes it, and the journal is empty.
      yield* Effect.gen(function* () {
        assert.deepStrictEqual(
          (yield* kept).map((one) => one.payload.by),
          ['Runs.keeps', 'Runs.started', 'Runs.ended'],
        )
        assert.isTrue(existsSync(journal))
        assert.strictEqual(readFileSync(journal, 'utf8'), '')
      }).pipe(Effect.provide(launch(file)))
    }),
  )

  it.effect('leaves an attempt of an older store, whose run attempt it doesn’t hold or holds at 1, moving as it did', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql`PRAGMA foreign_keys = OFF`
      const orphan = yield* admitted(1, `ratt_${hex(7)}`, 1)
      assert.strictEqual(yield* moveAttempt(orphan, { to: 'running', by: 'Runs.started', under: 1 }), 2)
      const id = yield* admitted(2, yield* runAttempt(1, 1), 1)
      assert.strictEqual(yield* moveAttempt(id, { to: 'running', by: 'Runs.started', under: 1 }), 2)
      assert.deepStrictEqual(yield* kept, [])
    }).pipe(Effect.provide(launch())),
  )

  it.live('goes up as the next launch reconciles a run attempt left active, which is that launch’s from then on', () =>
    Effect.gen(function* () {
      const file = profile()
      const before = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        // Its project is there, as what a launch says of a run it takes over is said of its project.
        yield* sql`INSERT INTO projects ${sql.insert({
          id: PROJECT,
          name: 'Checkout',
          slug: 'checkout',
          createdByActorId: (yield* Instance).personId,
          createdAt: AT,
        })}`
        const own = yield* runAttempt(1, 1)
        const ended = yield* runAttempt(2, 1, 'interrupted')
        return { own, ended, id: yield* admitted(1, own, 1), launch: (yield* Instance).id }
      }).pipe(Effect.provide(launch(file)))
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const instance = yield* Instance
        assert.notStrictEqual(instance.id, before.launch)
        assert.deepStrictEqual(yield* generationOf(before.own), {
          controllerGeneration: 2,
          controllerInstanceId: instance.id,
          state: 'active',
        })
        // One that had ended stays as it ended, the earlier launch's.
        assert.deepStrictEqual(yield* generationOf(before.ended), {
          controllerGeneration: 1,
          controllerInstanceId: before.launch,
          state: 'interrupted',
        })
        const said = yield* sql<{ type: string; payload: string }>`
          SELECT type, payload FROM record_events WHERE aggregate_type = 'run_attempt' AND aggregate_id = ${before.own}`
        assert.deepStrictEqual(
          said.map((one) => [one.type, JSON.parse(one.payload)]),
          [['run_attempt.taken_over', { reason: 'runtime_restarted', controllerGeneration: 2 }]],
        )
        // What the earlier launch left going still holds 1: refused, and kept; this launch moves it under 2.
        yield* sql`PRAGMA foreign_keys = OFF`
        assert.instanceOf(
          yield* Effect.flip(moveAttempt(before.id, { to: 'succeeded', set: { endedAt: AT }, by: 'Runs.ended', under: 1 })),
          StaleGeneration,
        )
        assert.lengthOf(yield* kept, 1)
        assert.strictEqual(yield* moveAttempt(before.id, { to: 'running', by: 'Runs.started', under: 2 }), 2)
      }).pipe(Effect.provide(launch(file)))
      // Each launch that finds it still active takes it over again.
      yield* Effect.gen(function* () {
        assert.strictEqual((yield* generationOf(before.own))?.controllerGeneration, 3)
      }).pipe(Effect.provide(launch(file)))
    }),
  )
})

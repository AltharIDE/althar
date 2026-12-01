import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Ids, newId, type ProjectId } from '@althar/domain'
import { Database, Ledger } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Layer, Queue } from 'effect'
import { SqlClient } from 'effect/sql'

import { Background, backgroundLayer } from '../src/Background'
import { RuntimeConfig, WebCrypto } from '../src/Config'
import { FollowUps, type TurnEnd } from '../src/FollowUps'
import { Instance } from '../src/Instance'
import type { LiveEvent } from '../src/Live'
import { timestamp } from '../src/records'
import { settle } from './support'

/*
 * What follows from a turn's end (FollowUps.ts): owed in the transaction that ends the turn, given to each reaction by
 * name once the turn's end is all done, and done once every reaction, and what each handed on, is over. A launch that
 * stops before then leaves it owed, and the next gives it again, once, saying so. A test settles for it.
 */

const config = Layer.succeed(RuntimeConfig, { worktreeRoot: tmpdir(), appVersion: 'test', deviceName: 'Host' })

/** A launch of the runtime as far as what follows a turn's end needs: the store, this launch and the registry. */
const launch = (filename = ':memory:') =>
  FollowUps.layer.pipe(
    Layer.provideMerge(Instance.layer),
    Layer.provideMerge(Ledger.layer),
    Layer.provideMerge(Database.layer({ filename })),
    Layer.provideMerge(WebCrypto),
    Layer.provideMerge(config),
    Layer.provideMerge(backgroundLayer),
  )

const profile = () => join(mkdtempSync(join(tmpdir(), 'althar-follow-ups-')), 'profile.sqlite')

/** A project for the turns' ends to belong to, as the store wants one. */
const project = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const instance = yield* Instance
  const id: ProjectId = yield* newId(Ids.project)
  yield* sql`INSERT INTO projects ${sql.insert({
    id,
    name: 'Checkout',
    slug: `checkout-${id.slice(-8)}`,
    createdByActorId: instance.personId,
    createdAt: yield* timestamp,
  })}`
  return id
})

const ended = (turnId: string, state = 'completed'): TurnEnd => ({ _tag: 'TurnEnded', threadId: 'thread', turnId, state })

/** A turn's end owed as a session owes one, in a transaction of its own. */
const owe = (projectId: ProjectId, turn: TurnEnd) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql.withTransaction((yield* FollowUps).turnEnded(projectId, turn))
  })

/** Owed, then given as the turn's end is said. */
const end = (projectId: ProjectId, turn: TurnEnd) =>
  Effect.flatMap(owe(projectId, turn), (owed) => Effect.flatMap(FollowUps, (followUps) => followUps.release(owed)))

/** What the store keeps of each turn's end, oldest first. */
const kept = Effect.flatMap(
  SqlClient.SqlClient,
  (sql) => sql<{ subjectId: string; state: string; claimedByInstanceId: string | null; attempts: number }>`
    SELECT subject_id, state, claimed_by_instance_id, attempts FROM work_items WHERE kind = 'turn_ended' ORDER BY created_at, rowid`,
)

/** A reaction that keeps what it is given, as `<name> <turn>`, and `again` after a restart. */
const keeping = (name: string, heard: Array<string>) =>
  Effect.flatMap(FollowUps, (followUps) =>
    followUps.afterTurn(name, (turn, { afterRestart }) =>
      Effect.sync(() => void heard.push(`${name} ${turn.turnId}${afterRestart ? ' again' : ''}`)),
    ),
  )

/** More turns of the scheduler than anything here takes to go as far as it can without the test. */
const turns = Effect.forEach(Array.from({ length: 12 }), () => Effect.yieldNow, { discard: true })

describe('what follows a turn’s end', () => {
  it.effect('is given to each reaction once, as turns ended, and done once all are over, one that failed too', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const instance = yield* Instance
      const heard: Array<string> = []
      yield* keeping('Test.first', heard)
      yield* keeping('Test.second', heard)
      yield* (yield* FollowUps).afterTurn('Test.broken', () => Effect.die(new Error('It broke.')))
      yield* end(projectId, ended('t1'))
      yield* end(projectId, ended('t2', 'failed'))
      yield* settle()
      assert.deepStrictEqual(
        heard.filter((one) => one.startsWith('Test.first')),
        ['Test.first t1', 'Test.first t2'],
      )
      assert.deepStrictEqual(
        heard.filter((one) => one.startsWith('Test.second')),
        ['Test.second t1', 'Test.second t2'],
      )
      assert.deepStrictEqual(yield* kept, [
        { subjectId: 't1', state: 'done', claimedByInstanceId: null, attempts: 1 },
        { subjectId: 't2', state: 'done', claimedByInstanceId: null, attempts: 1 },
      ])
      // Owed, it is held by this launch until it is given; settling waits for it.
      const owed = yield* owe(projectId, ended('t3'))
      assert.deepInclude((yield* kept)[2], { state: 'claimed', claimedByInstanceId: instance.id })
      const settled = yield* Effect.forkChild(settle())
      yield* turns
      assert.isUndefined(settled.pollUnsafe(), 'settle waits for a turn’s end owed and not yet given')
      yield* (yield* FollowUps).release(owed)
      yield* Fiber.join(settled)
      assert.include(heard, 'Test.first t3')
      assert.strictEqual((yield* kept)[2]?.state, 'done')
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('is done only once what a reaction handed on is over', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const followUps = yield* FollowUps
      const background = yield* Background
      const scope = yield* Effect.scope
      const gate = yield* Deferred.make<void>()
      const reacted = yield* Deferred.make<void>()
      yield* followUps.afterTurn('Test.handsOn', () =>
        Effect.andThen(followUps.later('Test.later', Deferred.await(gate), scope), Deferred.succeed(reacted, undefined)),
      )
      yield* end(projectId, ended('t1'))
      yield* Deferred.await(reacted)
      yield* turns
      assert.isTrue((yield* background.running).some((work) => work.name === 'Test.later' && work.busy))
      assert.strictEqual((yield* kept)[0]?.state, 'claimed')
      yield* Deferred.succeed(gate, undefined)
      yield* settle()
      assert.strictEqual((yield* kept)[0]?.state, 'done')
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('owed by a launch that stopped, is given again after a restart, saying so, and once done, never again', () =>
    Effect.gen(function* () {
      const file = profile()
      // The runtime stops between a turn's end and what follows from it: one never given, one given and cut short.
      yield* Effect.gen(function* () {
        const projectId = yield* project
        yield* owe(projectId, ended('t1'))
        yield* (yield* FollowUps).afterTurn('Test.cut', () => Effect.never)
        yield* end(projectId, ended('t2'))
        yield* turns
      }).pipe(Effect.scoped, Effect.provide(launch(file)))
      // Started again, every reaction listening first: each is given both, in the order their turns ended, as owed before.
      yield* Effect.gen(function* () {
        const heard: Array<string> = []
        yield* keeping('Test.again', heard)
        yield* (yield* FollowUps).resume
        yield* settle()
        assert.deepStrictEqual(heard, ['Test.again t1 again', 'Test.again t2 again'])
        assert.deepStrictEqual(
          (yield* kept).map((one) => [one.subjectId, one.state, one.attempts]),
          [
            ['t1', 'done', 2],
            ['t2', 'done', 2],
          ],
        )
      }).pipe(Effect.scoped, Effect.provide(launch(file)))
      // Done, they aren't given again.
      yield* Effect.gen(function* () {
        const heard: Array<string> = []
        yield* keeping('Test.later', heard)
        yield* (yield* FollowUps).resume
        yield* settle()
        assert.deepStrictEqual(heard, [])
      }).pipe(Effect.scoped, Effect.provide(launch(file)))
    }),
  )

  it.effect('keeps a reaction in its place among what its module hears, and one not in place goes at once', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const followUps = yield* FollowUps
      const background = yield* Background
      const heard = yield* Queue.unbounded<LiveEvent>()
      const gate = yield* Deferred.make<void>()
      const done: Array<string> = []
      const atOnce: Array<string> = []
      const inOrder = yield* followUps.afterTurn('Test.placed', (turn) => Effect.sync(() => void done.push(turn.turnId)), { inPlace: true })
      yield* followUps.afterTurn('Test.atOnce', (turn) => Effect.sync(() => void atOnce.push(turn.turnId)))
      // The module's own loop, which hears its other events as Live says them; the first held until the test lets it go.
      yield* background.run('Test.heard', (loop) =>
        Effect.forever(
          Effect.flatMap(Queue.take(heard), (event) =>
            loop.round(
              Effect.andThen(
                inOrder(event),
                event._tag === 'PersonSaid'
                  ? Effect.andThen(
                      event.threadId === 'before' ? Deferred.await(gate) : Effect.void,
                      Effect.sync(() => void done.push(event.threadId)),
                    )
                  : Effect.void,
              ),
            ),
          ),
        ),
      )
      yield* Queue.offer(heard, { _tag: 'PersonSaid', threadId: 'before' })
      // As a session ends a turn: given, then said, with nothing between; then the module hears more.
      const turn = ended('t1')
      yield* Effect.andThen(end(projectId, turn), Queue.offer(heard, turn))
      yield* Queue.offer(heard, { _tag: 'PersonSaid', threadId: 'after' })
      yield* turns
      assert.deepStrictEqual(done, [], 'the turn’s end waits for what the module heard before it')
      assert.deepStrictEqual(atOnce, ['t1'])
      yield* Deferred.succeed(gate, undefined)
      yield* settle()
      assert.deepStrictEqual(done, ['before', 't1', 'after'])
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )
})

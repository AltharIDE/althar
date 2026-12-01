import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Ids, newId, nodeAttemptLifecycle, type ProjectId } from '@althar/domain'
import { Database, Ledger } from '@althar/persistence-sqlite'
import { takeRefused } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Deferred, Duration, Effect, Exit, Fiber, Layer, Logger, Queue, Stream } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Background, backgroundLayer } from '../src/Background'
import { RuntimeConfig, WebCrypto } from '../src/Config'
import { type End, FollowUps, KEPT_DONE, type SessionEnd, SLOW_AGAIN, type TurnEnd } from '../src/FollowUps'
import { Instance } from '../src/Instance'
import type { LiveEvent } from '../src/Live'
import { move, timestamp } from '../src/records'
import { settle, tick } from './support'

/*
 * What follows from an end (FollowUps.ts), a turn's or a session's: owed in the transaction that makes it, given to each
 * reaction that takes it by name once it is all done, and done once every reaction, and what each handed on, is over. A
 * launch that stops before then leaves it owed, and the next gives it again, once, saying so. A test settles for it.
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

const went = (sessionId: string, state = 'lost'): SessionEnd => ({ _tag: 'SessionEnded', threadId: 'thread', sessionId, state })

/** An end owed as a session owes one, in a transaction of its own. */
const owe = (projectId: ProjectId, ending: End) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql.withTransaction((yield* FollowUps).owe(projectId, ending))
  })

/** Owed, then given as the end is said. */
const end = (projectId: ProjectId, ending: End) =>
  Effect.flatMap(owe(projectId, ending), (owed) => Effect.flatMap(FollowUps, (followUps) => followUps.release(owed)))

/** What the store keeps of each end of every kind, oldest first. */
const keptAll = Effect.flatMap(
  SqlClient.SqlClient,
  (sql) => sql<{ kind: string; subjectId: string; state: string; attempts: number; lastError: string | null }>`
    SELECT kind, subject_id, state, attempts, last_error FROM work_items ORDER BY created_at, rowid`,
)

/** What an end is of: its turn, or its session. */
const ofEnd = (ending: End) =>
  ending._tag === 'TurnEnded' ? ending.turnId : ending._tag === 'SessionEnded' ? ending.sessionId : ending.attentionId

/** What the store keeps of each turn's end, oldest first. */
const kept = Effect.flatMap(
  SqlClient.SqlClient,
  (sql) => sql<{ subjectId: string; state: string; claimedByInstanceId: string | null; attempts: number }>`
    SELECT subject_id, state, claimed_by_instance_id, attempts FROM work_items WHERE kind = 'turn_ended' ORDER BY created_at, rowid`,
)

/** A reaction that keeps what it is given, as `<name> <turn>`, and `again` after a restart. */
const keeping = (name: string, heard: Array<string>) =>
  Effect.flatMap(FollowUps, (followUps) =>
    followUps.after(name, ['TurnEnded'], (turn, { afterRestart }) =>
      Effect.sync(() => void heard.push(`${name} ${turn.turnId}${afterRestart ? ' again' : ''}`)),
    ),
  )

/** More turns of the scheduler than anything here takes to go as far as it can without the test. */
const turns = Effect.forEach(Array.from({ length: 12 }), () => Effect.yieldNow, { discard: true })

const said = (threadId: string): LiveEvent => ({ _tag: 'PersonSaid', threadId })

/** What runs, as `+name` and `-name`, and the most that ran at once: each runs over some turns of the scheduler. */
const running = () => {
  const seen = { now: 0, most: 0, order: [] as Array<string> }
  const run = (name: string, meanwhile: Effect.Effect<void> = Effect.void) =>
    Effect.gen(function* () {
      seen.now += 1
      seen.most = Math.max(seen.most, seen.now)
      seen.order.push(`+${name}`)
      yield* meanwhile
      yield* turns
      seen.now -= 1
      seen.order.push(`-${name}`)
    })
  return { seen, run }
}

/**
 * A module that hears other events on Live, as Runs, Changes and Helpers do: what it hears, as Live would say it, the test
 * gives it (`hear`); each it hears it keeps in `done`, the first only once the test lets it (`open`), and on `stop` its
 * loop ends as Runs' does where what it hears is interrupted.
 */
const hearing = Effect.gen(function* () {
  const events = yield* Queue.unbounded<LiveEvent>()
  const gate = yield* Deferred.make<void>()
  const done: Array<string> = []
  let first = true
  const heard = (event: LiveEvent): Effect.Effect<void> => {
    if (event._tag !== 'PersonSaid') return Effect.void
    const held = first ? Deferred.await(gate) : Effect.void
    first = false
    if (event.threadId === 'stop')
      return Effect.andThen(
        held,
        Effect.andThen(
          Effect.sync(() => void done.push('before-stop')),
          Effect.interrupt,
        ),
      )
    return Effect.andThen(
      held,
      Effect.sync(() => void done.push(event.threadId)),
    )
  }
  return {
    done,
    among: { name: 'Test.heard', events: Stream.fromQueue(events), heard },
    hear: (event: LiveEvent) => Queue.offer(events, event),
    open: Deferred.succeed(gate, undefined),
  }
})

describe('what follows a turn’s end', () => {
  it.effect('is given to each reaction once, as turns ended, and done once all are over, one that failed too', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const instance = yield* Instance
      const heard: Array<string> = []
      yield* keeping('Test.first', heard)
      yield* keeping('Test.second', heard)
      yield* (yield* FollowUps).after('Test.broken', ['TurnEnded'], () => Effect.die(new Error('It broke.')))
      yield* (yield* FollowUps).resume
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
      // What failed is kept with it, to read how it went.
      assert.deepStrictEqual(
        (yield* keptAll).map((one) => one.lastError),
        ['Test.broken: It broke.', 'Test.broken: It broke.'],
      )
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

  it.effect('never keeps a move refused under the tests as a reaction’s failure: the test that made it fails', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const sql = yield* SqlClient.SqlClient
      const followUps = yield* FollowUps
      // An attempt that ended, alone in the store, which a reaction moves back to waiting: no lifecycle draws that.
      yield* sql`PRAGMA foreign_keys = OFF`
      const id = `natt_${'0'.repeat(31)}1`
      yield* sql`INSERT INTO node_attempts ${sql.insert({
        id,
        projectId,
        nodeId: `node_${'0'.repeat(31)}1`,
        attemptNumber: 1,
        runAttemptId: `ratt_${'0'.repeat(31)}1`,
        controllerGeneration: 1,
        state: 'succeeded',
        admittedAt: '2026-11-30T09:00:00.000Z',
      })}`
      const forbidden = move(nodeAttemptLifecycle, 'node_attempts', id, { to: 'waiting_attention', by: 'Test.forbidden' })
      yield* followUps.after('Test.forbidden', ['TurnEnded'], () =>
        Effect.asVoid(Effect.provideService(forbidden, SqlClient.SqlClient, sql)),
      )
      yield* followUps.resume
      yield* end(projectId, ended('t1'))
      yield* settle()
      // Not kept as the reaction's failure, as one that broke is: told to the tests' setup, which fails the test that made it.
      assert.deepStrictEqual(
        (yield* keptAll).map((one) => one.lastError),
        [null],
      )
      assert.deepStrictEqual(takeRefused(), [
        `A node attempt may not move from succeeded to waiting_attention, which its lifecycle doesn't draw: by Test.forbidden (${id})`,
      ])
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('keeps what failed with what looks like a credential taken out, and only a line of it', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const followUps = yield* FollowUps
      yield* followUps.after('Test.leaky', ['TurnEnded'], (turn) =>
        Effect.fail(
          new Error(
            turn.turnId === 't1' ? 'The host said no to Bearer ghp_abcdefghijklmnopqrstuvwxyz0123' : `The host said: ${'x'.repeat(2_000)}`,
          ),
        ),
      )
      yield* followUps.resume
      yield* end(projectId, ended('t1'))
      yield* end(projectId, ended('t2'))
      yield* settle()
      const [first, second] = (yield* keptAll).map((one) => one.lastError ?? '')
      assert.strictEqual(first, 'Test.leaky: The host said no to Bearer [REDACTED]')
      assert.isAtMost(second?.length ?? 0, 'Test.leaky: '.length + 500)
      assert.isTrue(second?.endsWith('…'))
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('is done only once what a reaction handed on is over, and keeps what of it failed', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const followUps = yield* FollowUps
      const background = yield* Background
      const scope = yield* Effect.scope
      const gate = yield* Deferred.make<void>()
      const reacted = yield* Deferred.make<void>()
      // What it hands on goes on once the test lets it: after the first turn's end it goes through, after the second it fails.
      const late = (turnId: string) =>
        Effect.andThen(Deferred.await(gate), turnId === 't1' ? Effect.void : Effect.fail(new Error('It failed late.')))
      yield* followUps.after('Test.handsOn', ['TurnEnded'], (turn) =>
        Effect.andThen(followUps.later('Test.later', late(turn.turnId), scope), Deferred.succeed(reacted, undefined)),
      )
      yield* followUps.resume
      yield* end(projectId, ended('t1'))
      yield* Deferred.await(reacted)
      yield* turns
      assert.isTrue((yield* background.running).some((work) => work.name === 'Test.later' && work.busy))
      assert.strictEqual((yield* kept)[0]?.state, 'claimed')
      yield* Deferred.succeed(gate, undefined)
      yield* settle()
      assert.deepStrictEqual(
        (yield* keptAll).map((one) => [one.state, one.lastError]),
        [['done', null]],
      )
      yield* end(projectId, ended('t2'))
      yield* settle()
      assert.deepStrictEqual(
        (yield* keptAll).map((one) => [one.subjectId, one.state, one.lastError]),
        [
          ['t1', 'done', null],
          ['t2', 'done', 'Test.later: It failed late.'],
        ],
      )
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('refuses work handed on from a fiber a reaction forked, once what follows the end is done', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* project
      const followUps = yield* FollowUps
      const scope = yield* Effect.scope
      const gate = yield* Deferred.make<void>()
      const handed = yield* Deferred.make<Exit.Exit<unknown>>()
      // The reaction forks a fiber of its own, which hands work on only once the end is done.
      const late = Effect.andThen(
        Deferred.await(gate),
        Effect.flatMap(Effect.exit(followUps.later('Test.late', Effect.fail(new Error('It failed late.')), scope)), (exit) =>
          Deferred.succeed(handed, exit),
        ),
      )
      yield* followUps.after('Test.forks', ['TurnEnded'], () => Effect.asVoid(Effect.forkIn(late, scope)))
      yield* followUps.resume
      yield* end(projectId, ended('t1'))
      yield* settle()
      const done = yield* sql<{ updatedAt: string }>`SELECT updated_at FROM work_items`
      assert.deepStrictEqual(
        (yield* keptAll).map((one) => [one.state, one.lastError]),
        [['done', null]],
      )
      // A while later, so what marks it done again would say so.
      yield* TestClock.adjust(Duration.seconds(1))
      yield* Deferred.succeed(gate, undefined)
      const exit = yield* Deferred.await(handed)
      assert.isTrue(Exit.hasDies(exit))
      assert.include(String(Cause.squash(Exit.isFailure(exit) ? exit.cause : Cause.empty)), 'Test.late was handed on once')
      // What followed the end is as it was: not done again, nor what failed of it kept there.
      yield* settle()
      assert.deepStrictEqual(
        (yield* keptAll).map((one) => [one.state, one.lastError]),
        [['done', null]],
      )
      assert.deepStrictEqual(yield* sql<{ updatedAt: string }>`SELECT updated_at FROM work_items`, done)
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('owed by a launch that stopped, is given again after a restart, saying so, and once done, never again', () =>
    Effect.gen(function* () {
      const file = profile()
      // The runtime stops between a turn's end and what follows from it: one never given, one given and cut short.
      yield* Effect.gen(function* () {
        const projectId = yield* project
        yield* owe(projectId, ended('t1'))
        yield* (yield* FollowUps).after('Test.cut', ['TurnEnded'], () => Effect.never)
        yield* (yield* FollowUps).resume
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

  it.effect('gives a session’s end again after a restart, in the order owed among turns’ ends, only to what takes it', () =>
    Effect.gen(function* () {
      const file = profile()
      // The runtime stops between a session's end and what follows from it, with a turn's end owed on either side.
      yield* Effect.gen(function* () {
        const projectId = yield* project
        yield* owe(projectId, ended('t1'))
        yield* owe(projectId, went('s1'))
        yield* owe(projectId, ended('t2'))
      }).pipe(Effect.scoped, Effect.provide(launch(file)))
      yield* Effect.gen(function* () {
        const followUps = yield* FollowUps
        const heard: Array<string> = []
        yield* followUps.after('Test.both', ['TurnEnded', 'SessionEnded'], (ending, { afterRestart }) =>
          Effect.sync(() => void heard.push(`Test.both ${ofEnd(ending)}${afterRestart ? ' again' : ''}`)),
        )
        yield* keeping('Test.turns', heard)
        yield* followUps.resume
        yield* settle()
        assert.deepStrictEqual(
          heard.filter((one) => one.startsWith('Test.both')),
          ['Test.both t1 again', 'Test.both s1 again', 'Test.both t2 again'],
        )
        assert.deepStrictEqual(
          heard.filter((one) => one.startsWith('Test.turns')),
          ['Test.turns t1 again', 'Test.turns t2 again'],
        )
        // One of this launch goes to what takes it, and not to what takes only turns' ends.
        yield* end(yield* project, went('s2'))
        yield* settle()
        assert.deepStrictEqual(
          (yield* keptAll).map((one) => [one.kind, one.subjectId, one.state, one.attempts]),
          [
            ['turn_ended', 't1', 'done', 2],
            ['session_ended', 's1', 'done', 2],
            ['turn_ended', 't2', 'done', 2],
            ['session_ended', 's2', 'done', 1],
          ],
        )
        assert.deepStrictEqual(heard.slice(-1), ['Test.both s2'])
      }).pipe(Effect.scoped, Effect.provide(launch(file)))
    }),
  )

  it.effect('keeps a session’s end in its place among what its module hears, as a turn’s end', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const followUps = yield* FollowUps
      const module = yield* hearing
      const turnsOnly: Array<string> = []
      yield* followUps.after(
        'Test.placed',
        ['TurnEnded', 'SessionEnded'],
        (ending) => Effect.sync(() => void module.done.push(ofEnd(ending))),
        {
          among: module.among,
        },
      )
      yield* followUps.after('Test.turns', ['TurnEnded'], (turn) => Effect.sync(() => void turnsOnly.push(turn.turnId)))
      yield* followUps.resume
      yield* module.hear(said('before'))
      // A turn's end is given, then a session's; Live says the session's first, as two fibers can interleave.
      const [turn, session] = [ended('t1'), went('s1')]
      yield* end(projectId, turn)
      yield* end(projectId, session)
      yield* module.hear(session)
      yield* module.hear(turn)
      yield* module.hear(said('after'))
      yield* module.open
      yield* settle()
      assert.deepStrictEqual(module.done, ['before', 's1', 't1', 'after'])
      assert.deepStrictEqual(turnsOnly, ['t1'])
      assert.deepStrictEqual([...new Set((yield* keptAll).map((one) => one.state))], ['done'])
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('sweeps what followed an end once it has been done a week, and nothing still owed', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const followUps = yield* FollowUps
      yield* keeping('Test.kept', [])
      yield* followUps.resume
      yield* end(projectId, ended('old'))
      // As a launch that stopped before it gave it: owed still, however long ago.
      yield* followUps.drop(yield* owe(projectId, ended('owed')))
      yield* settle()
      yield* TestClock.adjust(Duration.subtract(KEPT_DONE, Duration.days(1)))
      yield* end(projectId, ended('newer'))
      yield* settle()
      yield* TestClock.adjust(Duration.days(2))
      yield* tick('FollowUps.sweep')
      assert.deepStrictEqual(
        (yield* keptAll).map((one) => [one.subjectId, one.state]),
        [
          ['owed', 'claimed'],
          ['newer', 'done'],
        ],
      )
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('gives an end owed nothing, as where its record failed, in its place, and keeps no work item of it', () =>
    Effect.gen(function* () {
      const followUps = yield* FollowUps
      const module = yield* hearing
      yield* followUps.after(
        'Test.placed',
        ['TurnEnded', 'SessionEnded'],
        (ending) => Effect.sync(() => void module.done.push(ofEnd(ending))),
        {
          among: module.among,
        },
      )
      yield* followUps.resume
      yield* module.hear(said('before'))
      const session = went('s1')
      yield* followUps.unowed(session)
      yield* module.hear(session)
      yield* module.hear(said('after'))
      yield* module.open
      yield* settle()
      assert.deepStrictEqual(module.done, ['before', 's1', 'after'])
      assert.deepStrictEqual(yield* keptAll, [])
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('keeps a reaction in its place among what its module hears, and one not in place goes at once', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const followUps = yield* FollowUps
      const module = yield* hearing
      const atOnce: Array<string> = []
      yield* followUps.after('Test.placed', ['TurnEnded'], (turn) => Effect.sync(() => void module.done.push(turn.turnId)), {
        among: module.among,
      })
      yield* followUps.after('Test.atOnce', ['TurnEnded'], (turn) => Effect.sync(() => void atOnce.push(turn.turnId)))
      yield* followUps.resume
      yield* module.hear(said('before'))
      // As a session ends a turn: given, then said; then the module hears more.
      const turn = ended('t1')
      yield* Effect.andThen(end(projectId, turn), module.hear(turn))
      yield* module.hear(said('after'))
      yield* turns
      assert.deepStrictEqual(module.done, [], 'the turn’s end waits for what the module heard before it')
      assert.deepStrictEqual(atOnce, ['t1'])
      yield* module.open
      yield* settle()
      assert.deepStrictEqual(module.done, ['before', 't1', 'after'])
      assert.deepStrictEqual(
        (yield* kept).map((one) => one.state),
        ['done'],
      )
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('runs turns’ ends in place as their module hears them, though they were given in another order', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const followUps = yield* FollowUps
      const module = yield* hearing
      yield* followUps.after('Test.placed', ['TurnEnded'], (turn) => Effect.sync(() => void module.done.push(turn.turnId)), {
        among: module.among,
      })
      yield* followUps.resume
      // Two turns end at once: A is given, then B; Live says B, then A, as two sessions' fibers can interleave.
      const [a, b] = [ended('A'), ended('B')]
      yield* end(projectId, a)
      yield* end(projectId, b)
      yield* module.hear(b)
      yield* module.hear(a)
      yield* module.open
      yield* settle()
      assert.deepStrictEqual(module.done, ['B', 'A'])
      assert.deepStrictEqual(
        (yield* kept).map((one) => [one.subjectId, one.state]),
        [
          ['A', 'done'],
          ['B', 'done'],
        ],
      )
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('keeps several turns’ ends each in its place, between what the module heard before and after it', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const followUps = yield* FollowUps
      const module = yield* hearing
      yield* followUps.after('Test.placed', ['TurnEnded'], (turn) => Effect.sync(() => void module.done.push(turn.turnId)), {
        among: module.among,
      })
      yield* followUps.resume
      const [a, b, c] = [ended('A'), ended('B'), ended('C')]
      yield* module.hear(said('before'))
      yield* end(projectId, a)
      yield* end(projectId, b)
      yield* module.hear(a)
      yield* module.hear(said('between'))
      yield* end(projectId, c)
      yield* module.hear(c)
      yield* module.hear(b)
      yield* module.hear(said('after'))
      yield* module.open
      yield* settle()
      assert.deepStrictEqual(module.done, ['before', 'A', 'between', 'C', 'B', 'after'])
      assert.deepStrictEqual([...new Set((yield* kept).map((one) => one.state))], ['done'])
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('goes on in the order given once its module stops hearing Live, rather than wait for a place that won’t come', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const followUps = yield* FollowUps
      const module = yield* hearing
      yield* followUps.after('Test.placed', ['TurnEnded'], (turn) => Effect.sync(() => void module.done.push(turn.turnId)), {
        among: module.among,
      })
      yield* followUps.resume
      // Given, and not heard yet, as the module's loop ends: as Runs' does where what it hears is interrupted.
      yield* end(projectId, ended('A'))
      yield* end(projectId, ended('B'))
      yield* module.hear(said('stop'))
      yield* module.open
      yield* settle()
      assert.deepStrictEqual(module.done, ['before-stop', 'A', 'B'])
      // And what is given after goes on too.
      yield* end(projectId, ended('C'))
      yield* settle()
      assert.deepStrictEqual(module.done, ['before-stop', 'A', 'B', 'C'])
      assert.deepStrictEqual([...new Set((yield* kept).map((one) => one.state))], ['done'])
    }).pipe(Effect.scoped, Effect.provide(launch())),
  )

  it.effect('runs what an earlier launch owed first, one at a time, before this launch’s and before its module hears anything', () =>
    Effect.gen(function* () {
      const file = profile()
      yield* Effect.gen(function* () {
        const projectId = yield* project
        yield* owe(projectId, ended('old-1'))
        yield* owe(projectId, ended('old-2'))
      }).pipe(Effect.scoped, Effect.provide(launch(file)))
      yield* Effect.gen(function* () {
        const projectId = yield* project
        const followUps = yield* FollowUps
        const events = yield* Queue.unbounded<LiveEvent>()
        const runs = running()
        yield* followUps.after(
          'Test.placed',
          ['TurnEnded'],
          (turn, { afterRestart }) => runs.run(`${turn.turnId}${afterRestart ? ' again' : ''}`),
          {
            among: {
              name: 'Test.heard',
              events: Stream.fromQueue(events),
              heard: (event) => (event._tag === 'PersonSaid' ? runs.run(event.threadId) : Effect.void),
            },
          },
        )
        // A turn of this launch ends, and its module hears more, before what the earlier one owed is given again: as a step
        // carried on as Althar starts may end its turn while the rest of the runtime is still being made.
        const live = ended('live')
        yield* end(projectId, live)
        yield* Queue.offer(events, said('heard'))
        yield* Queue.offer(events, live)
        yield* turns
        assert.deepStrictEqual(runs.seen.order, [], 'nothing of this launch runs before what was owed is given again')
        yield* followUps.resume
        yield* settle()
        assert.strictEqual(runs.seen.most, 1)
        assert.deepStrictEqual(runs.seen.order, [
          '+old-1 again',
          '-old-1 again',
          '+old-2 again',
          '-old-2 again',
          '+heard',
          '-heard',
          '+live',
          '-live',
        ])
      }).pipe(Effect.scoped, Effect.provide(launch(file)))
    }),
  )

  it.effect('says in one line what it gave again after a restart, and marks failed what it couldn’t read, saying so', () => {
    const lines: Array<string> = []
    const logger = Logger.make(({ logLevel, message }) => {
      if (logLevel === 'Info' || logLevel === 'Warn') lines.push(`${logLevel} ${String(Array.isArray(message) ? message[0] : message)}`)
    })
    return Effect.gen(function* () {
      const file = profile()
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const projectId = yield* project
        yield* owe(projectId, ended('t1'))
        yield* owe(projectId, went('s1'))
        yield* owe(projectId, ended('t2'))
        yield* owe(projectId, went('s2'))
        // Kept by a release that read it otherwise.
        yield* sql`UPDATE work_items SET payload = '{"threadId":1}' WHERE subject_id = 's2'`
      }).pipe(Effect.scoped, Effect.provide(launch(file)))
      yield* Effect.gen(function* () {
        const followUps = yield* FollowUps
        yield* followUps.after('Test.both', ['TurnEnded', 'SessionEnded'], () => Effect.void)
        yield* followUps.resume
        yield* settle()
        assert.deepStrictEqual(
          (yield* keptAll).map((one) => [one.subjectId, one.state, one.lastError]),
          [
            ['t1', 'done', null],
            ['s1', 'done', null],
            ['t2', 'done', null],
            ['s2', 'failed', 'What it keeps of what ended couldn’t be read.'],
          ],
        )
        assert.deepStrictEqual(
          lines.filter((line) => line.includes('earlier launch owed')),
          [
            'Warn What an earlier launch owed couldn’t be read: it is marked failed',
            'Info Given again what an earlier launch owed: 2 turns’ ends and a session’s end',
          ],
        )
      }).pipe(Effect.scoped, Effect.provide(Layer.merge(launch(file), Logger.layer([logger]))))
    })
  })

  it.effect('says once in the log that what an earlier launch owed is taking long, while its module waits for it', () => {
    const warned: Array<string> = []
    const logger = Logger.make(({ logLevel, message }) => {
      if (logLevel === 'Warn') warned.push(String(Array.isArray(message) ? message[0] : message))
    })
    return Effect.gen(function* () {
      const file = profile()
      yield* Effect.gen(function* () {
        yield* owe(yield* project, ended('old'))
      }).pipe(Effect.scoped, Effect.provide(launch(file)))
      yield* Effect.gen(function* () {
        const projectId = yield* project
        const followUps = yield* FollowUps
        const gate = yield* Deferred.make<void>()
        const runs = running()
        yield* followUps.after('Test.slow', ['TurnEnded'], (turn, { afterRestart }) =>
          runs.run(`${turn.turnId}${afterRestart ? ' again' : ''}`, afterRestart ? Deferred.await(gate) : Effect.void),
        )
        yield* followUps.resume
        yield* end(projectId, ended('live'))
        yield* turns
        yield* TestClock.adjust(SLOW_AGAIN)
        yield* turns
        assert.deepStrictEqual(runs.seen.order, ['+old again'])
        assert.deepStrictEqual(
          warned.filter((line) => line.includes('taking long')),
          ['What an earlier launch owed Test.slow is taking long: it hears nothing until it is over'],
        )
        yield* Deferred.succeed(gate, undefined)
        yield* settle()
        assert.deepStrictEqual(runs.seen.order, ['+old again', '-old again', '+live', '-live'])
      }).pipe(Effect.scoped, Effect.provide(Layer.merge(launch(file), Logger.layer([logger]))))
    })
  })

  it.effect('says so once a launch, however many of this launch’s ends wait, and its module’s loop with them', () => {
    const warned: Array<string> = []
    const logger = Logger.make(({ logLevel, message }) => {
      if (logLevel === 'Warn') warned.push(String(Array.isArray(message) ? message[0] : message))
    })
    return Effect.gen(function* () {
      const file = profile()
      yield* Effect.gen(function* () {
        yield* owe(yield* project, ended('old'))
      }).pipe(Effect.scoped, Effect.provide(launch(file)))
      yield* Effect.gen(function* () {
        const projectId = yield* project
        const followUps = yield* FollowUps
        const events = yield* Queue.unbounded<LiveEvent>()
        const gate = yield* Deferred.make<void>()
        const runs = running()
        yield* followUps.after(
          'Test.slow',
          ['TurnEnded'],
          (turn, { afterRestart }) =>
            runs.run(`${turn.turnId}${afterRestart ? ' again' : ''}`, afterRestart ? Deferred.await(gate) : Effect.void),
          { among: { name: 'Test.heard', events: Stream.fromQueue(events), heard: () => Effect.void } },
        )
        yield* followUps.resume
        // Two of this launch's turns end, and its module hears them, while what the earlier launch owed takes long.
        const [one, two] = [ended('live-1'), ended('live-2')]
        yield* end(projectId, one)
        yield* end(projectId, two)
        yield* Queue.offerAll(events, [one, two])
        yield* turns
        yield* TestClock.adjust(SLOW_AGAIN)
        yield* turns
        assert.deepStrictEqual(
          warned.filter((line) => line.includes('taking long')),
          ['What an earlier launch owed Test.slow is taking long: it hears nothing until it is over'],
        )
        yield* Deferred.succeed(gate, undefined)
        yield* settle()
        assert.deepStrictEqual(runs.seen.order, ['+old again', '-old again', '+live-1', '-live-1', '+live-2', '-live-2'])
      }).pipe(Effect.scoped, Effect.provide(Layer.merge(launch(file), Logger.layer([logger]))))
    })
  })

  it.effect('lets go what waited for its place as its module’s loop dies, before what comes after, and warns', () => {
    const warned: Array<string> = []
    const logger = Logger.make(({ logLevel, message }) => {
      if (logLevel === 'Warn') warned.push(String(Array.isArray(message) ? message[0] : message))
    })
    return Effect.gen(function* () {
      yield* Effect.gen(function* () {
        const projectId = yield* project
        const followUps = yield* FollowUps
        const events = yield* Queue.unbounded<LiveEvent>()
        const gate = yield* Deferred.make<void>()
        const started = yield* Deferred.make<void>()
        const runs = running()
        const held = Effect.andThen(Deferred.succeed(started, undefined), Deferred.await(gate))
        yield* followUps.after('Test.placed', ['TurnEnded'], (turn) => runs.run(turn.turnId, turn.turnId === 'A' ? held : Effect.void), {
          // Its loop ends on an interrupt, as Runs' does where what it hears is interrupted.
          among: {
            name: 'Test.heard',
            events: Stream.fromQueue(events),
            heard: (event) => (event._tag === 'PersonSaid' ? Effect.interrupt : Effect.void),
          },
        })
        // Another module's loop, which hears each turn's end as Live says it and ends only as the runtime closes: that says nothing.
        const calm = yield* Queue.unbounded<LiveEvent>()
        yield* followUps.after('Test.calm', ['TurnEnded'], () => Effect.void, {
          among: { name: 'Test.calmly', events: Stream.fromQueue(calm), heard: () => Effect.void },
        })
        yield* followUps.resume
        // A, then B given; the loop hears B, then ends before it hears A, which it lets go.
        const [a, b, c] = [ended('A'), ended('B'), ended('C')]
        yield* end(projectId, a)
        yield* end(projectId, b)
        yield* Queue.offerAll(calm, [a, b])
        yield* Queue.offer(events, b)
        yield* Queue.offer(events, said('stop'))
        yield* Deferred.await(started)
        // Given after it, C waits for A.
        yield* end(projectId, c)
        yield* Queue.offer(calm, c)
        yield* turns
        assert.deepStrictEqual(runs.seen.order, ['+B', '-B', '+A'])
        yield* Deferred.succeed(gate, undefined)
        yield* settle()
        assert.strictEqual(runs.seen.most, 1)
        assert.deepStrictEqual(runs.seen.order, ['+B', '-B', '+A', '-A', '+C', '-C'])
        assert.deepStrictEqual([...new Set((yield* kept).map((one) => one.state))], ['done'])
      }).pipe(Effect.scoped)
      assert.deepStrictEqual(
        warned.filter((line) => line.includes('stopped hearing Live')),
        ['Test.heard stopped hearing Live: what follows goes on in the order given'],
      )
    }).pipe(Effect.provide(Layer.merge(launch(), Logger.layer([logger]))))
  })
})

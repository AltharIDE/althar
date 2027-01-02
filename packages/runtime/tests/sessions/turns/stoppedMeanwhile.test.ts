import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Fiber, Option, type Scope } from 'effect'
import { SqlClient } from 'effect/sql'
import { vi } from 'vitest'

import { Coordinator } from '../../../src/coordinator/coordinator'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { Instance } from '../../../src/store/instance/instance'
import { Sessions } from '../../../src/sessions/sessions'
import { notices, repository, runtime, settle, task, turns, until } from '../../support/support'

/*
 * What the person says or stops while something else is under way: an agent
 * that stops, a turn made ready or refused, a crash between their words and
 * an agent's start. What they said after a Stop goes, and what they said
 * before it waits.
 */

/** A prompt that fails with these words was refused, its agent at another still, which the fake can't be made to say. */
const REFUSED = 'At another prompt still'
vi.mock(import('../../../src/sessions/state'), async (original) => {
  const state = await original()
  return {
    ...state,
    errorClassOf: (failure, failed) =>
      Option.isSome(failure) && 'message' in failure.value && String(failure.value.message).includes(REFUSED)
        ? 'turn_in_progress'
        : state.errorClassOf(failure, failed),
  }
})

const over = (row: { readonly state: string }) => row.state !== 'pending' && row.state !== 'delivered'
const database = () => join(mkdtempSync(join(tmpdir(), 'althar-stopped-meanwhile-')), 'profile.sqlite')
const say = (threadId: string, body: string, quiet = false, sender: 'window' | 'socket' = 'window') =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    return yield* sessions.send({
      envelope: yield* Runtime.envelope('thread.send', { threadId, body }),
      threadId,
      body,
      sender: { kind: sender },
      quiet,
    })
  })

/** A lead whose brief is over. */
const led = Effect.gen(function* () {
  const sessions = yield* Sessions
  const { task: created } = yield* task()
  yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
  yield* until(turns(created.threadId), (rows) => rows.length === 1 && rows.every(over))
  return created.threadId
})

/** Holds the turns that come as they are made ready, claimed and yet to go out, until the test lets them. */
const holdingTurns = Effect.gen(function* () {
  const sessions = yield* Sessions
  const ready = yield* Deferred.make<void>()
  const go = yield* Deferred.make<void>()
  yield* sessions.gateTurns((_lead, work) => Effect.as(work(Effect.andThen(Deferred.succeed(ready, undefined), Deferred.await(go))), true))
  return { ready: Deferred.await(ready), go: Deferred.succeed(go, undefined) }
})

const inputs = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ body: string; state: string; held: number }>`
      SELECT body, state, held_for_person AS held FROM user_inputs WHERE thread_id = ${threadId} ORDER BY sequence`
    return rows.map((one) => [one.body, one.state, one.held])
  })

/** The record as a crash now would leave it, for another launch. */
const crash = Effect.gen(function* () {
  const snapshot = database()
  const sql = yield* SqlClient.SqlClient
  yield* sql`VACUUM INTO ${snapshot}`
  return snapshot
})

const states = (threadId: string) => Effect.map(turns(threadId), (rows) => rows.map((one) => one.state))

/** Nothing more comes of what waits, in what is under way and a while after it, in milliseconds. */
const stays = (threadId: string, count: number, after = 300) =>
  Effect.gen(function* () {
    yield* settle()
    yield* Effect.sleep(Duration.millis(after))
    assert.lengthOf(yield* turns(threadId), count)
  })

describe('what the person says as an agent stops', () => {
  const stopping = (
    meanwhile: (threadId: string) => Effect.Effect<unknown, unknown, Effect.Services<ReturnType<typeof say>> | Scope.Scope>,
  ) =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const threadId = yield* led
      const held = yield* holdingTurns
      yield* say(threadId, 'Fix it')
      yield* held.ready
      const stop = yield* Effect.forkChild(sessions.stop(threadId))
      const sql = yield* SqlClient.SqlClient
      yield* until(sql`SELECT id FROM record_events WHERE type = 'provider_session.stop_requested'`, (rows) => rows.length === 1)
      yield* meanwhile(threadId)
      assert.isTrue(Option.isSome(yield* sessions.running(threadId)), 'it still stops')
      yield* held.go
      yield* Fiber.join(stop)
      return threadId
    })

  it.live('starts another on it', () =>
    Effect.gen(function* () {
      const threadId = yield* stopping((id) => say(id, 'Go on'))
      yield* until(turns(threadId), (rows) => rows.length === 3 && rows.every(over))
      assert.deepStrictEqual(yield* states(threadId), ['completed', 'interrupted', 'completed'])
      assert.deepStrictEqual(yield* inputs(threadId), [
        ['Fix it', 'delivered', 0],
        ['Go on', 'delivered', 0],
      ])
    }).pipe(Effect.provide(runtime(':memory:', {}, { stopGrace: Duration.seconds(30) }))),
  )

  it.live('doesn’t wait for a message still being made ready, as its attachments are', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task: created } = yield* task()
      const { threadId } = created
      const asked = yield* Deferred.make<void>()
      yield* sessions.gateTurns((_lead, work) => Effect.as(Effect.andThen(Deferred.succeed(asked, undefined), work(Effect.void)), true))
      yield* Effect.forkScoped(sessions.accepting(threadId, Effect.never), { startImmediately: true })
      yield* sessions.start({ threadId, agentId: 'codex' })
      // Its first turn, let in, goes on to its wait for the rest of what they say: what comes before is the store's, at hand.
      yield* Deferred.await(asked)
      yield* Effect.repeat(Effect.yieldNow, { times: 200 })
      // Far sooner than an agent is given to end its turn.
      assert.isTrue(Option.isSome(yield* sessions.stop(threadId).pipe(Effect.timeoutOption(Duration.seconds(10)))), 'it still stops')
      assert.lengthOf(yield* turns(threadId), 0)
    }).pipe(Effect.scoped, Effect.provide(runtime(':memory:', {}, { stopGrace: Duration.seconds(30) }))),
  )

  it.live('starts none where they stop it again after, nor does the next launch', () =>
    Effect.gen(function* () {
      const snapshot = database()
      const threadId = yield* Effect.gen(function* () {
        const sessions = yield* Sessions
        const threadId = yield* stopping((id) =>
          Effect.andThen(say(id, 'Go on'), Effect.forkChild(Effect.ignore(sessions.stop(id)), { startImmediately: true })),
        )
        yield* stays(threadId, 2)
        assert.isTrue(Option.isNone(yield* sessions.running(threadId)))
        const sql = yield* SqlClient.SqlClient
        yield* sql`VACUUM INTO ${snapshot}`
        return threadId
      }).pipe(Effect.provide(runtime(':memory:', {}, { stopGrace: Duration.seconds(30) })))
      yield* stays(threadId, 2).pipe(Effect.provide(runtime(snapshot)))
    }),
  )

  it.live('starts none where they stop the thread again as that one starts, nor does the next launch', () =>
    Effect.gen(function* () {
      const { threadId, snapshot } = yield* Effect.gen(function* () {
        const sessions = yield* Sessions
        const starting = yield* Deferred.make<void>()
        const place = yield* Deferred.make<void>()
        const threadId = yield* stopping((id) =>
          Effect.andThen(
            say(id, 'Go on'),
            sessions.gateStarts(() => Effect.andThen(Deferred.succeed(starting, undefined), Effect.as(Deferred.await(place), Effect.void))),
          ),
        )
        yield* Deferred.await(starting)
        yield* Effect.ignore(sessions.stop(threadId))
        yield* Deferred.succeed(place, undefined)
        yield* stays(threadId, 2)
        return { threadId, snapshot: yield* crash }
      }).pipe(Effect.provide(runtime(':memory:', {}, { stopGrace: Duration.seconds(30) })))
      yield* Effect.gen(function* () {
        yield* stays(threadId, 2)
        assert.deepStrictEqual(yield* inputs(threadId), [
          ['Fix it', 'queued', 0],
          ['Go on', 'queued', 0],
        ])
        // It goes with the next one the person starts.
        const sessions = yield* Sessions
        yield* sessions.start({ threadId, agentId: 'codex' })
        yield* until(turns(threadId), (rows) => rows.length === 3 && rows.every(over))
        assert.deepStrictEqual((yield* inputs(threadId)).at(-1), ['Go on', 'delivered', 0])
      }).pipe(Effect.provide(runtime(snapshot)))
    }),
  )

  it.live('says so in the thread where none can start on it', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const threadId = yield* stopping((id) =>
        Effect.andThen(
          say(id, 'Go on'),
          sessions.gateStarts(() => Effect.die('No place')),
        ),
      )
      yield* until(notices(threadId), (rows) => rows.some((one) => one.title === 'The waiting message could not resume.'))
      assert.deepStrictEqual((yield* inputs(threadId)).at(-1), ['Go on', 'queued', 0])
    }).pipe(Effect.provide(runtime(':memory:', {}, { stopGrace: Duration.seconds(30) }))),
  )

  it.live('starts none for quiet news', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const threadId = yield* stopping((id) => say(id, 'News.', true))
      yield* stays(threadId, 2)
      assert.isTrue(Option.isNone(yield* sessions.running(threadId)))
    }).pipe(Effect.provide(runtime(':memory:', {}, { stopGrace: Duration.seconds(30) }))),
  )
})

/** A project's coordinator, its first turn over. */
const coordinating = Effect.gen(function* () {
  const coordinator = yield* Coordinator
  const projects = yield* Projects
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  const threadId = yield* coordinator.thread(project.projectId)
  yield* told(threadId, 'hello', false)
  yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
  return threadId
})

/** What the coordinator is told: the person's words, or, quiet, their answer passed on, or news. */
const told = (threadId: string, body: string, quiet = true, origin: 'news' | 'system' = 'system') =>
  Effect.gen(function* () {
    const coordinator = yield* Coordinator
    const { personId, systemId } = yield* Instance
    yield* coordinator.say({
      envelope: yield* Runtime.envelope('thread.send', { threadId, body }, undefined, origin === 'news' ? systemId : personId),
      threadId,
      body,
      disposition: 'after_current',
      ...(quiet ? { quiet } : { sender: { kind: 'window' as const } }),
      origin,
    })
  })

describe('what a coordinator is told as it stops', () => {
  /** Told `meanwhile` as it stops, its prompt still on its way to its agent, which its stop waits for. */
  const stopping = (meanwhile: (threadId: string) => ReturnType<typeof told>) => {
    const asked = Deferred.makeUnsafe<void>()
    const goes = Deferred.makeUnsafe<void>()
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const threadId = yield* coordinating
      yield* told(threadId, 'Fix it', false)
      yield* Deferred.await(asked)
      const stop = yield* Effect.forkChild(sessions.stop(threadId))
      yield* until(sql`SELECT id FROM record_events WHERE type = 'provider_session.stop_requested'`, (rows) => rows.length === 1)
      yield* meanwhile(threadId)
      const snapshot = yield* crash
      yield* Deferred.succeed(goes, undefined)
      yield* Fiber.join(stop)
      return { threadId, snapshot }
    }).pipe((told) => ({
      told,
      held: async (text: string) => {
        if (!text.includes('Fix it')) return
        Effect.runSync(Deferred.succeed(asked, undefined))
        await Effect.runPromise(Deferred.await(goes))
      },
    }))
  }

  it.live('starts another, where it is the person’s answer, and so does the next launch', () =>
    Effect.gen(function* () {
      const answered = (threadId: string) =>
        Effect.gen(function* () {
          yield* until(inputs(threadId), (rows) => rows.at(-1)?.[1] === 'delivered')
          assert.strictEqual((yield* inputs(threadId)).at(-1)?.[0], 'They said yes.')
        })
      const { told: stops, held } = stopping((id) => told(id, 'They said yes.'))
      const { threadId, snapshot } = yield* Effect.tap(stops, (stopped) => answered(stopped.threadId)).pipe(
        Effect.provide(runtime(':memory:', { promptAsked: held }, { stopGrace: Duration.seconds(30) })),
      )
      yield* answered(threadId).pipe(Effect.provide(runtime(snapshot)))
    }),
  )

  it.live('starts none, where it is news', () =>
    Effect.gen(function* () {
      const { told: stops, held } = stopping((id) => told(id, 'News.', true, 'news'))
      const { threadId, snapshot } = yield* Effect.tap(stops, (stopped) => stays(stopped.threadId, 2)).pipe(
        Effect.provide(runtime(':memory:', { promptAsked: held }, { stopGrace: Duration.seconds(30) })),
      )
      yield* Effect.gen(function* () {
        yield* stays(threadId, 2)
        assert.deepStrictEqual((yield* inputs(threadId)).at(-1), ['News.', 'queued', 0])
      }).pipe(Effect.provide(runtime(snapshot)))
    }),
  )
})

describe('a crash between the person’s words and an agent’s start', () => {
  it.live('is carried on at launch, where they said it after a Stop', () =>
    Effect.gen(function* () {
      const snapshot = database()
      const threadId = yield* Effect.gen(function* () {
        const sessions = yield* Sessions
        const sql = yield* SqlClient.SqlClient
        const threadId = yield* led
        yield* sessions.stop(threadId)
        yield* say(threadId, 'Go on')
        yield* sql`VACUUM INTO ${snapshot}`
        return threadId
      }).pipe(Effect.provide(runtime()))
      yield* Effect.gen(function* () {
        yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
        assert.deepStrictEqual(yield* inputs(threadId), [['Go on', 'delivered', 0]])
      }).pipe(Effect.provide(runtime(snapshot)))
    }),
  )

  it.live('stays as it was, where they stopped the thread after it', () =>
    Effect.gen(function* () {
      const snapshot = database()
      const threadId = yield* Effect.gen(function* () {
        const sessions = yield* Sessions
        const sql = yield* SqlClient.SqlClient
        const threadId = yield* led
        yield* sessions.gateTurns(() => Effect.succeed(false))
        yield* say(threadId, 'Fix it')
        yield* sessions.stop(threadId)
        yield* sql`VACUUM INTO ${snapshot}`
        return threadId
      }).pipe(Effect.provide(runtime()))
      yield* Effect.gen(function* () {
        yield* stays(threadId, 1)
        assert.deepStrictEqual(yield* inputs(threadId), [['Fix it', 'queued', 0]])
      }).pipe(Effect.provide(runtime(snapshot)))
    }),
  )

  it.live('is carried on where the coordinator they said it to never had an agent', () =>
    Effect.gen(function* () {
      const snapshot = database()
      const threadId = yield* Effect.gen(function* () {
        const coordinator = yield* Coordinator
        const projects = yield* Projects
        const sql = yield* SqlClient.SqlClient
        const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const threadId = yield* coordinator.thread(project.projectId)
        yield* say(threadId, 'hello')
        yield* sql`VACUUM INTO ${snapshot}`
        return threadId
      }).pipe(Effect.provide(runtime()))
      yield* Effect.gen(function* () {
        yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
        assert.deepStrictEqual(yield* inputs(threadId), [['hello', 'delivered', 0]])
      }).pipe(Effect.provide(runtime(snapshot)))
    }),
  )
})

describe('the person’s stop of a turn whose agent has yet to have it', () => {
  it.live('holds a socket’s words too, whatever launch comes after', () =>
    Effect.gen(function* () {
      const { threadId, snapshot } = yield* Effect.gen(function* () {
        const sessions = yield* Sessions
        const threadId = yield* led
        const held = yield* holdingTurns
        yield* say(threadId, 'Fix it', false, 'socket')
        yield* held.ready
        yield* sessions.interrupt(threadId, 'person', true)
        yield* held.go
        yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
        return { threadId, snapshot: yield* crash }
      }).pipe(Effect.provide(runtime()))
      yield* Effect.gen(function* () {
        yield* stays(threadId, 2)
        assert.deepStrictEqual(yield* inputs(threadId), [['Fix it', 'queued', 1]])
        yield* say(threadId, 'Go on')
        const sessions = yield* Sessions
        yield* sessions.startLast(threadId)
        yield* until(turns(threadId), (rows) => rows.length === 3 && rows.every(over))
        assert.deepStrictEqual(yield* inputs(threadId), [
          ['Fix it', 'delivered', 0],
          ['Go on', 'delivered', 0],
        ])
      }).pipe(Effect.provide(runtime(snapshot)))
    }),
  )

  it.live('of nothing at all calls off no Try again', () => {
    let fails = false
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const threadId = yield* led
      fails = true
      yield* say(threadId, 'Fix it')
      yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
      assert.strictEqual((yield* states(threadId)).at(-1), 'failed')
      fails = false
      yield* sessions.interrupt(threadId, 'person', true)
      assert.isTrue(yield* sessions.tryAgain(threadId, true))
      yield* until(turns(threadId), (rows) => rows.length === 3 && rows.every(over))
      assert.deepStrictEqual(yield* states(threadId), ['completed', 'failed', 'completed'])
    }).pipe(
      Effect.provide(
        runtime(':memory:', {
          promptAsked: () => {
            if (fails) throw new Error('It broke.')
          },
        }),
      ),
    )
  })

  it.live('calls off a Try again that is still reading what failed, nor does the next launch start one', () => {
    let fails = false
    return Effect.gen(function* () {
      const { threadId, snapshot } = yield* Effect.gen(function* () {
        const sessions = yield* Sessions
        const sql = yield* SqlClient.SqlClient
        const threadId = yield* led
        fails = true
        yield* say(threadId, 'Fix it')
        yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
        yield* sessions.stop(threadId)
        // The store is held as they press Try again, then Stop.
        const held = yield* Deferred.make<void>()
        const goes = yield* Deferred.make<void>()
        const holding = yield* Effect.forkChild(
          sql.withTransaction(Effect.andThen(Deferred.succeed(held, undefined), Deferred.await(goes))),
        )
        yield* Deferred.await(held)
        const trying = yield* Effect.forkChild(Effect.exit(sessions.tryAgain(threadId, true)), { startImmediately: true })
        const stop = yield* Effect.forkChild(Effect.exit(sessions.stop(threadId)), { startImmediately: true })
        yield* Deferred.succeed(goes, undefined)
        yield* Fiber.join(holding)
        assert.strictEqual((yield* Fiber.join(stop))._tag, 'Success', 'there was a start to stop')
        assert.strictEqual((yield* Fiber.join(trying))._tag, 'Failure')
        yield* stays(threadId, 2)
        assert.isTrue(Option.isNone(yield* sessions.running(threadId)))
        // As it failed: theirs to try again.
        assert.deepStrictEqual(yield* inputs(threadId), [['Fix it', 'delivered', 0]])
        assert.isTrue(yield* sessions.retryable(threadId))
        return { threadId, snapshot: yield* crash }
      }).pipe(
        Effect.provide(
          runtime(':memory:', {
            promptAsked: () => {
              if (fails) throw new Error('It broke.')
            },
          }),
        ),
      )
      yield* stays(threadId, 2).pipe(Effect.provide(runtime(snapshot)))
    })
  })

  it.live('calls it off as it is made ready, and what they said by then waits for their word', () => {
    const asked: Array<string> = []
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const threadId = yield* led
      const held = yield* holdingTurns
      yield* say(threadId, 'Fix it')
      yield* held.ready
      yield* say(threadId, 'And this')
      yield* sessions.interrupt(threadId, 'person', true)
      yield* held.go
      yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
      assert.deepStrictEqual(yield* states(threadId), ['completed', 'interrupted'])
      yield* until(notices(threadId), (rows) => rows.some((one) => one.title === 'Interrupted by you.'))
      assert.deepStrictEqual(yield* inputs(threadId), [
        ['Fix it', 'queued', 1],
        ['And this', 'queued', 1],
      ])
      yield* stays(threadId, 2)
      assert.lengthOf(asked, 1)
      yield* say(threadId, 'Go on')
      yield* until(turns(threadId), (rows) => rows.length === 3 && rows.every(over))
      assert.deepStrictEqual(yield* inputs(threadId), [
        ['Fix it', 'delivered', 0],
        ['And this', 'delivered', 0],
        ['Go on', 'delivered', 0],
      ])
      assert.lengthOf(asked, 2)
    }).pipe(Effect.provide(runtime(':memory:', { promptAsked: (text) => void asked.push(text) })))
  })

  it.live('calls off one that waits for a place, and none that gives what they said since', () => {
    const asked: Array<string> = []
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const threadId = yield* led
      // Nothing waits: there is nothing to stop.
      yield* sessions.interrupt(threadId, 'person', true)
      yield* say(threadId, 'Fix it')
      yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
      const waits = yield* Deferred.make<void>()
      const place = yield* Deferred.make<void>()
      yield* sessions.gateTurns((_lead, work) =>
        Effect.gen(function* () {
          yield* Deferred.succeed(waits, undefined)
          yield* Deferred.await(place)
          yield* work(Effect.void)
          return true
        }),
      )
      yield* say(threadId, 'And this')
      yield* Deferred.await(waits)
      yield* sessions.interrupt(threadId, 'person', true)
      yield* Deferred.succeed(place, undefined)
      yield* until(turns(threadId), (rows) => rows.length === 3 && rows.every(over))
      assert.deepStrictEqual(yield* states(threadId), ['completed', 'completed', 'interrupted'])
      yield* sessions.interrupt(threadId, 'person', true)
      yield* say(threadId, 'Go on')
      yield* until(turns(threadId), (rows) => rows.length === 4 && rows.every(over))
      assert.strictEqual((yield* states(threadId)).at(-1), 'completed')
      assert.lengthOf(asked, 3)
      assert.include(asked.at(-1), 'And this')
      assert.include(asked.at(-1), 'Go on')
    }).pipe(Effect.provide(runtime(':memory:', { promptAsked: (text) => void asked.push(text) })))
  })

  it.live('keeps one its agent refused from being tried again', () => {
    let refuses: Promise<void> | undefined
    let asks: (() => void) | undefined
    const asked: Array<string> = []
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const threadId = yield* led
      let refuse: () => void = () => {}
      refuses = new Promise((resolve) => (refuse = resolve))
      const asking = new Promise<void>((resolve) => (asks = resolve))
      yield* say(threadId, 'Fix it')
      yield* Effect.promise(() => asking)
      yield* sessions.interrupt(threadId, 'person', true)
      refuse()
      yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
      assert.deepStrictEqual(
        (yield* turns(threadId)).map((one) => [one.state, one.errorClass]),
        [
          ['completed', null],
          ['interrupted', null],
        ],
      )
      // It would be tried again a second after.
      yield* stays(threadId, 2, 1300)
      assert.lengthOf(asked, 2)
      assert.deepStrictEqual(yield* inputs(threadId), [['Fix it', 'queued', 1]])
    }).pipe(
      Effect.provide(
        runtime(':memory:', {
          promptAsked: async (text) => {
            asked.push(text)
            if (refuses === undefined) return
            asks?.()
            await refuses
            throw new Error(REFUSED)
          },
        }),
      ),
    )
  })
})

describe('a prompt its agent never had', () => {
  it.live('goes at the next launch, where this one ends before it is tried again', () => {
    let refuses = false
    return Effect.gen(function* () {
      const { threadId, refused, snapshot } = yield* Effect.gen(function* () {
        const threadId = yield* led
        refuses = true
        yield* say(threadId, 'Fix it')
        // Tried again each second: a busy computer may see the second try, or a later one.
        const refused = yield* until(turns(threadId), (rows) => rows.length > 1 && rows.every(over))
        assert.strictEqual(refused.at(-1)?.errorClass, 'turn_in_progress')
        return { threadId, refused: refused.length, snapshot: yield* crash }
      }).pipe(
        Effect.provide(
          runtime(':memory:', {
            promptAsked: () => {
              if (refuses) throw new Error(REFUSED)
            },
          }),
        ),
      )
      yield* Effect.gen(function* () {
        yield* until(turns(threadId), (rows) => rows.length > refused && rows.at(-1)?.state === 'completed')
        assert.deepStrictEqual(yield* inputs(threadId), [['Fix it', 'delivered', 0]])
      }).pipe(Effect.provide(runtime(snapshot)))
    })
  })
})

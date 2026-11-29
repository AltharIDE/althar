import type { ActorId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit } from 'effect'
import type { SqlClient } from 'effect/sql'

import type { Busy } from '../src/Busy'
import type { Plans } from '../src/Plans'
import type { Sessions } from '../src/Sessions'
import { cancelWaitingTurn, upNextMove } from '../src/upNextMoves'

/*
 * The person moving a row of Up next (upNextMoves.ts, ADR-065), each service
 * a stub that notes what it was asked: a row Up next orders moves; a plan
 * waiting to start starts where it was put, and leaves no place behind where
 * it started at once, didn't start, or failed to; anything else is none.
 * Letting go of a task's waiting turns notes each before letting them go.
 */

const ACTOR = 'actor_person' as ActorId

/** What the stubs were asked, in order. */
type Asked = Array<string>

/** A database that answers each query with the rows given for its first words, and notes what it ran. */
const database = (asked: Asked, rows: Record<string, ReadonlyArray<unknown>>, fails: ReadonlyArray<string> = []) =>
  ((strings: TemplateStringsArray, ...values: ReadonlyArray<unknown>) => {
    const query = strings.join('?').replace(/\s+/g, ' ').trim()
    asked.push(`sql ${query} [${values.join(', ')}]`)
    const key = Object.keys(rows).find((start) => query.startsWith(start))
    return fails.some((start) => query.startsWith(start))
      ? Effect.fail('database down')
      : Effect.succeed(key === undefined ? [] : rows[key])
  }) as unknown as SqlClient.SqlClient

const busyOf = (asked: Asked, moves: boolean, letGo: ReadonlyArray<string> = []) =>
  ({
    move: (taskId: string, to: number, joining?: boolean) =>
      Effect.sync(() => {
        asked.push(`move ${taskId} ${to}${joining === true ? ' joining' : ''}`)
        return moves
      }),
    letGo: (taskId: string) =>
      Effect.sync(() => {
        asked.push(`let go ${taskId}`)
        return letGo
      }),
  }) as unknown as Busy['Service']

const plansOf = (asked: Asked, started: Effect.Effect<'running' | 'waiting' | null, unknown>) =>
  ({
    start: (planId: string, actorId: ActorId) =>
      Effect.andThen(
        Effect.sync(() => asked.push(`start ${planId} by ${actorId}`)),
        started,
      ),
  }) as unknown as Plans['Service']

const PROPOSED = { 'SELECT id FROM task_plans': [{ id: 'plan_1' }] }
const PLACE_GOES = 'sql UPDATE tasks SET line_at = NULL WHERE id = ? AND line_at IS NOT NULL [task_1]'

describe('moving a row of Up next', () => {
  it.effect('moves a row Up next orders, and asks after no plan', () =>
    Effect.gen(function* () {
      const asked: Asked = []
      const move = upNextMove(busyOf(asked, true), plansOf(asked, Effect.die('unused')), database(asked, PROPOSED))
      assert.strictEqual(yield* move('task_1', 2, ACTOR), 'moved')
      assert.deepStrictEqual(asked, ['move task_1 2'])
    }),
  )

  it.effect('is none for a task with neither a row nor a plan waiting to start', () =>
    Effect.gen(function* () {
      const asked: Asked = []
      const move = upNextMove(busyOf(asked, false), plansOf(asked, Effect.die('unused')), database(asked, {}))
      assert.strictEqual(yield* move('task_1', 0, ACTOR), 'none')
      assert.strictEqual(asked.length, 2)
      assert.match(asked[1]!, /^sql SELECT id FROM task_plans WHERE task_id = \? AND state = 'proposed'.* \[task_1\]$/)
    }),
  )

  it.effect('starts a plan waiting for a place where it was put, and keeps the place it waits in', () =>
    Effect.gen(function* () {
      const asked: Asked = []
      const move = upNextMove(busyOf(asked, false), plansOf(asked, Effect.succeed('waiting')), database(asked, PROPOSED))
      assert.strictEqual(yield* move('task_1', 1, ACTOR), 'started')
      // Put first, then started: its first step stands at that place as soon as it waits.
      assert.deepStrictEqual(asked.slice(2), ['move task_1 1 joining', 'start plan_1 by actor_person'])
    }),
  )

  it.effect('lets the place go where the plan started at once, or didn’t start at all', () =>
    Effect.gen(function* () {
      for (const [started, said] of [
        ['running', 'started'],
        [null, 'none'],
      ] as const) {
        const asked: Asked = []
        const move = upNextMove(busyOf(asked, false), plansOf(asked, Effect.succeed(started)), database(asked, PROPOSED))
        assert.strictEqual(yield* move('task_1', 1, ACTOR), said)
        assert.deepStrictEqual(asked.slice(2), ['move task_1 1 joining', 'start plan_1 by actor_person', PLACE_GOES])
      }
    }),
  )

  it.effect('lets the place go where starting fails, and says the start’s failure, though letting go fails too', () =>
    Effect.gen(function* () {
      for (const fails of [[], ['UPDATE tasks']]) {
        const asked: Asked = []
        const move = upNextMove(busyOf(asked, false), plansOf(asked, Effect.fail('no workflow')), database(asked, PROPOSED, fails))
        const exit = yield* Effect.exit(move('task_1', 3, ACTOR))
        assert.deepStrictEqual(exit, Exit.fail('no workflow'))
        assert.deepStrictEqual(asked.slice(2), [
          'move task_1 3 joining',
          'start plan_1 by actor_person',
          'sql UPDATE tasks SET line_at = NULL WHERE id = ? [task_1]',
        ])
      }
    }),
  )
})

describe('letting go of a task’s waiting turns', () => {
  it.effect('notes each waiting thread before letting the task go, and says how many threads let go', () =>
    Effect.gen(function* () {
      const asked: Asked = []
      const sessions = {
        noteQueued: (threadId: string) => Effect.sync(() => asked.push(`note ${threadId}`)),
      } as unknown as Sessions['Service']
      const cancel = cancelWaitingTurn(
        busyOf(asked, false, ['thread_lead', 'thread_review']),
        sessions,
        database(asked, { 'SELECT id FROM threads': [{ id: 'thread_lead' }, { id: 'thread_review' }] }),
      )
      assert.strictEqual(yield* cancel('task_1'), 2)
      assert.match(asked[0]!, /^sql SELECT id FROM threads WHERE task_id = \? AND waits_for_place IS NOT NULL .*'helper:%'.* \[task_1\]$/)
      assert.deepStrictEqual(asked.slice(1), ['note thread_lead', 'note thread_review', 'let go task_1'])
    }),
  )

  it.effect('notes nothing where nothing waits, and lets nothing go', () =>
    Effect.gen(function* () {
      const asked: Asked = []
      const sessions = { noteQueued: () => Effect.die('unused') } as unknown as Sessions['Service']
      assert.strictEqual(yield* cancelWaitingTurn(busyOf(asked, false), sessions, database(asked, {}))('task_1'), 0)
      assert.deepStrictEqual(asked.slice(1), ['let go task_1'])
    }),
  )
})

import type { ActorId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import type { SqlClient } from 'effect/sql'

import type { Busy } from '../../../src/workflow/busy/busy'
import type { Plans } from '../../../src/workflow/plans/plans'
import { upNextMove } from '../../../src/workflow/busy/upNextMoves'

/*
 * A row of Up next moved by the person (upNextMoves.ts): a waiting row moves,
 * a plan starts where it was put, and one that doesn't come to wait there
 * keeps no place in the line.
 */

/** The move against a busy that has the row or not, and a plan that starts as said; what it did, and what it wrote. */
const moved = (given: { readonly waiting?: boolean; readonly plan?: boolean; readonly starts?: Effect.Effect<unknown, Error> }) =>
  Effect.gen(function* () {
    const did: Array<string> = []
    const busy = {
      move: (_taskId: string, to: number, pending?: boolean) =>
        Effect.sync(() => {
          did.push(`move to ${to}${pending === true ? ' before it starts' : ''}`)
          return given.waiting === true
        }),
    } as unknown as Busy['Service']
    const plans = {
      start: (planId: string) =>
        Effect.andThen(
          Effect.sync(() => did.push(`start ${planId}`)),
          given.starts ?? Effect.succeed(null),
        ),
    } as unknown as Plans['Service']
    const sql = ((parts: TemplateStringsArray) =>
      Effect.sync(() => {
        const statement = parts.join('?')
        if (statement.includes('SELECT')) return given.plan === true ? [{ id: 'plan_1' }] : []
        did.push('leave the line')
        return []
      })) as unknown as SqlClient.SqlClient
    const outcome = yield* Effect.result(upNextMove(busy, plans, sql)('tsk_1', 2, 'act_1' as ActorId))
    return { outcome: outcome._tag === 'Success' ? outcome.success : 'failed', did }
  })

describe('moving a row of Up next', () => {
  it.effect('moves a row that waits for a place, and starts nothing', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* moved({ waiting: true }), { outcome: 'moved', did: ['move to 2'] })
    }),
  )

  it.effect('leaves alone a task with no row and no plan to start', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* moved({}), { outcome: 'none', did: ['move to 2'] })
    }),
  )

  const put = ['move to 2', 'move to 2 before it starts', 'start plan_1']

  it.effect('starts a plan at the place it was put, which it keeps while it waits there', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* moved({ plan: true, starts: Effect.succeed('waiting') }), { outcome: 'started', did: put })
    }),
  )

  it.effect('keeps no place for a plan that started at once, or didn’t start', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* moved({ plan: true, starts: Effect.succeed('started') }), {
        outcome: 'started',
        did: [...put, 'leave the line'],
      })
      assert.deepStrictEqual(yield* moved({ plan: true, starts: Effect.succeed(null) }), {
        outcome: 'none',
        did: [...put, 'leave the line'],
      })
    }),
  )

  it.effect('keeps no place for a plan whose start failed, and says it failed', () =>
    Effect.gen(function* () {
      assert.deepStrictEqual(yield* moved({ plan: true, starts: Effect.fail(new Error('No agent')) }), {
        outcome: 'failed',
        did: [...put, 'leave the line'],
      })
    }),
  )
})

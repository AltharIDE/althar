import { script } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Sessions } from '../../../src/sessions/sessions'
import { FollowUps } from '../../../src/store/records/followUps'
import * as Runtime from '../../../src/runtime'
import { fakeAgents, items, runtime, task, turns, until } from '../../support/support'

/*
 * A turn whose record fails half-way, for another reason than a full disk: what it gives is never lost with it, nor what
 * follows from its end, and what it said is given to an agent once.
 */

const over = (row: { readonly state: string }) => row.state !== 'pending' && row.state !== 'delivered'

const say = (threadId: string, body: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    return yield* sessions.send({
      envelope: yield* Runtime.envelope('thread.send', { threadId, body }),
      threadId,
      body,
      sender: { kind: 'window' },
    })
  })

/** Has the store refuse a write, until it is let. */
const refusing = (on: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql.unsafe(`CREATE TRIGGER refused ${on} BEGIN SELECT RAISE(ABORT, 'Refused for a test'); END`)
    return sql.unsafe('DROP TRIGGER refused')
  })

describe('a turn whose record fails half-way', () => {
  it.live('goes back to wait with its brief where it couldn’t be recorded as delivered, and is given once it can be', () => {
    const agent = script({ lead: [[{ say: 'On it.' }]] })
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* task('Mend the layout')
      const lets = yield* refusing(`BEFORE UPDATE ON turn_deliveries WHEN NEW.state = 'delivered' AND OLD.state = 'pending'`)
      yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      yield* until(turns(created.threadId), (rows) => rows.length === 1 && rows.every(over))
      yield* lets
      const rows = yield* until(turns(created.threadId), (all) => all.some((row) => row.state === 'completed'))
      assert.strictEqual(rows[0]?.state, 'interrupted')
      const given = yield* sql<{ prompt: string }>`SELECT prompt FROM turn_deliveries WHERE state = 'completed'`
      assert.lengthOf(given, 1)
      assert.include(given[0]?.prompt ?? '', 'Mend the layout')
      assert.lengthOf(agent.given, 1)
    }).pipe(Effect.provide(runtime(':memory:', {}, { agents: fakeAgents({ script: agent }) })))
  })

  it.live('ends once its end can be recorded, and what follows from it is given', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task: created } = yield* task()
      const followed: Array<string> = []
      yield* (yield* FollowUps).after('Test.followed', ['TurnEnded'], (turn) => Effect.sync(() => void followed.push(turn.turnId)))
      yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      yield* until(turns(created.threadId), (rows) => rows.length === 1 && rows.every(over))
      const lets = yield* refusing(`BEFORE UPDATE ON turn_deliveries WHEN NEW.state = 'completed'`)
      yield* say(created.threadId, 'Check the refunds too.')
      yield* until(turns(created.threadId), (rows) => rows.length === 2 && rows[1]?.state === 'delivered')
      yield* until(sessions.busy(created.threadId), (busy) => !busy)
      yield* lets
      const rows = yield* until(turns(created.threadId), (all) => all.every(over))
      assert.deepStrictEqual(
        rows.map((row) => row.state),
        ['completed', 'completed'],
      )
      yield* until(
        Effect.sync(() => followed),
        (all) => all.length === 2,
      )
      assert.deepStrictEqual(
        followed,
        rows.map((row) => row.id),
      )
    }).pipe(Effect.scoped, Effect.provide(runtime())),
  )

  it.live('tells what follows from its end though its thread can’t be told how it went', () => {
    const agent = script({ lead: [[{ say: 'On it.' }, { steered: 'takes' }]] })
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task: created } = yield* task()
      const followed: Array<string> = []
      yield* (yield* FollowUps).after('Test.followed', ['TurnEnded'], (turn) => Effect.sync(() => void followed.push(turn.state)))
      yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      yield* until(items(created.threadId), (all) => all.some((item) => item.kind === 'agent_message'))
      yield* refusing(`BEFORE INSERT ON thread_items WHEN NEW.content LIKE '%"role":"interrupted"%'`)
      yield* sessions.interrupt(created.threadId, 'person')
      yield* until(
        Effect.sync(() => followed),
        (all) => all.length === 1,
      )
      assert.deepStrictEqual(followed, ['interrupted'])
    }).pipe(Effect.scoped, Effect.provide(runtime(':memory:', {}, { agents: fakeAgents({ script: agent, steers: true }) })))
  })
})

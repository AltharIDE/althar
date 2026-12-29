import { type ActorId, type ProjectId, type ThreadId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { statements } from '../../src/migrations/0131_queued_answers'
import { seedRun } from '../fixtures'
import { InMemory, WebCrypto } from '../support'

const Env = Layer.mergeAll(InMemory, WebCrypto)

/** A minute of the day the thread's questions were answered on. */
const at = (minute: number) => `2026-01-01T00:${String(minute).padStart(2, '0')}:00.000Z`

const OPENING = 'Earlier in this thread, the agent then on it asked the person a question. The person answered:'

const GO = { id: 'go', question: 'Proceed?', options: [{ value: 'yes', label: 'Yes' }] }

interface On {
  readonly projectId: ProjectId
  readonly threadId: ThreadId
  readonly actorId: ActorId
}

/** A question the person answered, by its number, as an earlier release kept it. */
const answered = (on: On, n: number, minute: number, payload: object = { fields: [GO], answers: { go: { values: ['yes'] } } }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const id = `attn_${String(n).padStart(32, '0')}`
    yield* sql`INSERT INTO attention_requests ${sql.insert({
      id,
      projectId: on.projectId,
      threadId: on.threadId,
      kind: 'question',
      payload: JSON.stringify(payload),
      state: 'answered',
      createdAt: at(0),
      answeredAt: at(minute),
    })}`
    return id
  })

/** A message Althar put in the thread's queue, by its number. */
const queued = (on: On, n: number, minute: number, lines: string, state = 'queued', senderKind = 'internal') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const id = `input_${String(n).padStart(32, '0')}`
    yield* sql`INSERT INTO user_inputs ${sql.insert({
      id,
      projectId: on.projectId,
      threadId: on.threadId,
      sequence: n,
      commandId: `cmd_${String(n).padStart(32, '0')}`,
      disposition: 'after_current',
      body: `${OPENING}\n${lines}`,
      authorActorId: on.actorId,
      senderKind,
      state,
      acceptedAt: at(minute),
    })}`
    return id
  })

/** Which message tells each question's answer, by the questions' ids, once the store is upgraded. */
const told = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  for (const statement of statements) yield* sql.unsafe(statement)
  const rows = yield* sql<{ id: string; toldAs: string | null }>`
    SELECT id, payload ->> '$.toldAs' AS told_as FROM attention_requests ORDER BY id`
  return Object.fromEntries(rows.map((row) => [row.id, row.toldAs]))
})

describe('answers an earlier release left in the queue', () => {
  it.effect('are each found for one question, the latest answered in those words', () =>
    Effect.gen(function* () {
      const on = yield* seedRun
      const first = yield* answered(on, 1, 1)
      const second = yield* answered(on, 2, 3)
      const third = yield* answered(on, 3, 5)
      // Told straight to its agent, after the last was queued.
      const later = yield* answered(on, 4, 9)
      yield* queued(on, 1, 2, 'Proceed? Yes', 'delivered')
      const two = yield* queued(on, 2, 4, 'Proceed? Yes', 'noted')
      const three = yield* queued(on, 3, 6, 'Proceed? Yes')
      assert.deepStrictEqual(yield* told, { [first]: null, [second]: two, [third]: three, [later]: null })
    }).pipe(Effect.provide(Env)),
  )

  it.effect('are known by every field’s words, and only as Althar’s own message on that thread', () =>
    Effect.gen(function* () {
      const on = yield* seedRun
      const other = yield* seedRun
      const herbs = {
        id: 'it’s "a"',
        question: 'Which herbs?',
        options: [
          { value: 'basil', label: 'Basil' },
          { value: 'mint', label: 'Mint' },
        ],
      }
      const why = { id: 'why', question: 'Why?', options: [] }
      const many = yield* answered(on, 1, 1, {
        fields: [herbs, why, GO],
        answers: { 'it’s "a"': { values: ['mint', 'basil'], words: 'and thyme' }, why: { values: [], words: 'Sun.\n\nAnd rain.' } },
      })
      const kept = yield* answered(on, 2, 1, { fields: [why], answers: { why: { values: [], words: 'No.' } }, waitsForPlace: at(1) })
      const elsewhere = yield* answered(other, 3, 1)
      const typed = yield* answered(on, 4, 1)
      const message = yield* queued(on, 1, 2, 'Which herbs? Mint, Basil, and thyme\nWhy? Sun.\n\nAnd rain.\nProceed? (no answer)')
      yield* queued(on, 2, 2, 'Why? No.')
      // The person's own message, in the same words.
      yield* queued(on, 3, 2, 'Proceed? Yes', 'queued', 'window')
      assert.deepStrictEqual(yield* told, { [many]: message, [kept]: null, [elsewhere]: null, [typed]: null })
    }).pipe(Effect.provide(Env)),
  )
})
